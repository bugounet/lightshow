//! Hue's DTLS 1.2 PSK transport using statically linked OpenSSL.
use std::{
    cell::RefCell,
    ffi::{c_char, c_int, c_uint, CString},
    net::{Ipv4Addr, UdpSocket},
    os::windows::io::AsRawSocket,
    ptr, thread,
    time::{Duration, Instant},
};

#[path = "openssl.rs"]
mod openssl;
use openssl::*;

type Error = String;

#[link(name = "ws2_32")]
extern "system" {
    fn WSAGetLastError() -> c_int;
}

struct Psk {
    identity: CString,
    key: [u8; 16],
}
thread_local! { static HANDSHAKE: RefCell<Option<Psk>> = const { RefCell::new(None) }; }

unsafe extern "C" fn psk_callback(
    _: *mut Ssl,
    _: *const c_char,
    identity: *mut c_char,
    ilen: c_uint,
    key: *mut u8,
    klen: c_uint,
) -> c_uint {
    HANDSHAKE.with(|slot| {
        let guard = slot.borrow();
        let Some(psk) = guard.as_ref() else { return 0 };
        let bytes = psk.identity.as_bytes_with_nul();
        if bytes.len() > ilen as usize || klen < 16 || identity.is_null() || key.is_null() {
            return 0;
        }
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), identity.cast(), bytes.len());
            ptr::copy_nonoverlapping(psk.key.as_ptr(), key, 16);
        }
        16
    })
}

pub(super) struct Connection {
    ssl: *mut Ssl,
    socket: UdpSocket,
}
// Moving sole ownership between workers is safe. OpenSSL is never used concurrently.
unsafe impl Send for Connection {}

impl Connection {
    pub(super) fn connect(
        ip: Ipv4Addr,
        port: u16,
        identity: &str,
        hex: &str,
    ) -> Result<Self, Error> {
        let identity = CString::new(identity)
            .map_err(|_| tr!("Invalid Hue identity", "Identité Hue incorrecte"))?;
        if hex.len() != 32 || !hex.is_ascii() {
            return Err(tr!("Invalid DTLS key", "Clé DTLS incorrecte").into());
        }
        let mut key = [0; 16];
        for (i, dst) in key.iter_mut().enumerate() {
            *dst = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
                .map_err(|_| tr!("Invalid DTLS key", "Clé DTLS incorrecte"))?;
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        socket.connect((ip, port)).map_err(|e| e.to_string())?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        unsafe {
            let context = SSL_CTX_new(DTLS_client_method());
            if context.is_null() {
                return Err(tr!(
                    "Could not initialize DTLS",
                    "Initialisation DTLS impossible"
                )
                .into());
            }
            let ssl = SSL_new(context);
            SSL_CTX_free(context);
            if ssl.is_null() {
                return Err(tr!("DTLS session unavailable", "Session DTLS indisponible").into());
            }
            let connection = Self { ssl, socket };
            if SSL_set_cipher_list(ssl, b"PSK-AES128-GCM-SHA256\0".as_ptr().cast()) != 1 {
                return Err(tr!(
                    "PSK-AES128-GCM-SHA256 cipher unavailable",
                    "Chiffrement PSK-AES128-GCM-SHA256 indisponible"
                )
                .into());
            }
            SSL_set_psk_client_callback(ssl, psk_callback);
            connection.attach_socket()?;
            HANDSHAKE.with(|cell| *cell.borrow_mut() = Some(Psk { identity, key }));
            let result = connection.handshake();
            HANDSHAKE.with(|cell| *cell.borrow_mut() = None);
            result?;
            Ok(connection)
        }
    }
    fn attach_socket(&self) -> Result<(), Error> {
        let fd = c_int::try_from(self.socket.as_raw_socket())
            .map_err(|_| "Handle UDP hors plage OpenSSL")?;
        let unavailable = tr!(
            "Could not initialize UDP/DTLS",
            "Initialisation UDP/DTLS impossible"
        );
        unsafe {
            let bio = BIO_new_dgram(fd, BIO_NOCLOSE);
            if bio.is_null() {
                return Err(unavailable.into());
            }
            // SSL owns the BIO, and the Rust socket owns the underlying handle.
            SSL_set_bio(self.ssl, bio, bio);
            let peer = BIO_ADDR_new();
            if peer.is_null() {
                return Err(unavailable.into());
            }
            let connected = BIO_ctrl(bio, BIO_CTRL_DGRAM_DETECT_PEER_ADDR, 0, peer.cast()) > 0
                && BIO_ctrl(bio, BIO_CTRL_DGRAM_SET_CONNECTED, 0, peer.cast()) > 0;
            BIO_ADDR_free(peer);
            if !connected {
                return Err(unavailable.into());
            }
        }
        Ok(())
    }
    fn handshake(&self) -> Result<(), Error> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            unsafe {
                ERR_clear_error();
                let ret = SSL_connect(self.ssl);
                if ret == 1 {
                    return Ok(());
                }
                let err = SSL_get_error(self.ssl, ret);
                if !matches!(err, SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE) {
                    return Err(tr_format!(
                        "DTLS handshake rejected (SSL {err}, Winsock {})",
                        "Négociation DTLS refusée (SSL {err}, Winsock {})",
                        WSAGetLastError()
                    ));
                }
                SSL_ctrl(self.ssl, DTLS_CTRL_HANDLE_TIMEOUT, 0, ptr::null_mut());
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(tr!(
            "The bridge did not respond on UDP 2100 (DTLS).",
            "Le pont ne répond pas sur UDP 2100 (DTLS)."
        )
        .into())
    }
    pub(super) fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        unsafe {
            ERR_clear_error();
            let n = SSL_write(self.ssl, data.as_ptr().cast(), data.len() as c_int);
            if n == data.len() as c_int {
                Ok(())
            } else {
                Err(format!(
                    "Envoi HueStream interrompu (DTLS {})",
                    SSL_get_error(self.ssl, n)
                ))
            }
        }
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            SSL_shutdown(self.ssl);
            SSL_free(self.ssl);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::ffi::CStr;

    unsafe extern "C" fn server_key(
        _: *mut Ssl,
        identity: *const c_char,
        dst: *mut u8,
        limit: c_uint,
    ) -> c_uint {
        if identity.is_null() || dst.is_null() || limit < 16 {
            return 0;
        }
        if unsafe { CStr::from_ptr(identity) }.to_bytes() != b"lightshow-test" {
            return 0;
        }
        unsafe {
            ptr::write_bytes(dst, 0xab, 16);
        }
        16
    }

    pub(in crate::hue) fn receive_one(socket: UdpSocket) -> Result<Vec<u8>, String> {
        socket
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let mut peek = [0; 1500];
        let (_, peer) = socket
            .peek_from(&mut peek)
            .map_err(|e| format!("No ClientHello: {e}"))?;
        socket.connect(peer).unwrap();
        socket.set_nonblocking(true).unwrap();
        unsafe {
            let ctx = SSL_CTX_new(DTLS_server_method());
            assert!(!ctx.is_null());
            let ssl = SSL_new(ctx);
            SSL_CTX_free(ctx);
            assert!(!ssl.is_null());
            let connection = Connection { ssl, socket };
            connection.attach_socket()?;
            SSL_set_psk_server_callback(ssl, server_key);
            assert_eq!(
                SSL_set_cipher_list(ssl, b"PSK-AES128-GCM-SHA256\0".as_ptr().cast()),
                1
            );
            let deadline = Instant::now() + Duration::from_secs(6);
            let mut connected = false;
            let mut buffer = [0; 200];
            while Instant::now() < deadline {
                ERR_clear_error();
                let ret = if connected {
                    SSL_read(ssl, buffer.as_mut_ptr().cast(), buffer.len() as c_int)
                } else {
                    SSL_accept(ssl)
                };
                if ret > 0 {
                    if connected {
                        return Ok(buffer[..ret as usize].to_vec());
                    }
                    connected = true;
                    continue;
                }
                let err = SSL_get_error(ssl, ret);
                if !matches!(err, SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE) {
                    return Err(format!("Serveur DTLS: {err}"));
                }
                SSL_ctrl(ssl, DTLS_CTRL_HANDLE_TIMEOUT, 0, ptr::null_mut());
                thread::sleep(Duration::from_millis(10));
            }
            Err("DTLS server timed out".into())
        }
    }
    #[test]
    fn rust_dtls_sender_talks_to_openssl_on_loopback() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let server = thread::spawn(move || receive_one(socket));
        let result = Connection::connect(
            Ipv4Addr::LOCALHOST,
            port,
            "lightshow-test",
            &"ab".repeat(16),
        )
        .and_then(|mut stream| stream.send(b"HueStream loopback"));
        let received = server.join().unwrap();
        assert!(result.is_ok(), "client: {result:?}; server: {received:?}");
        assert_eq!(received.unwrap(), b"HueStream loopback");
    }
}
