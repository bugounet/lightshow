//! OpenSSL's public DTLS and datagram BIO ABI used by the Hue transport.
use std::ffi::{c_char, c_int, c_long, c_uint, c_void};

#[repr(C)]
pub(super) struct Ssl {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct SslCtx {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct SslMethod {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct Bio {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct BioAddr {
    _private: [u8; 0],
}

pub(super) const BIO_NOCLOSE: c_int = 0;
pub(super) const BIO_CTRL_DGRAM_SET_CONNECTED: c_int = 32;
pub(super) const BIO_CTRL_DGRAM_DETECT_PEER_ADDR: c_int = 93;
pub(super) const DTLS_CTRL_HANDLE_TIMEOUT: c_int = 74;
pub(super) const SSL_ERROR_WANT_READ: c_int = 2;
pub(super) const SSL_ERROR_WANT_WRITE: c_int = 3;

type ClientPsk =
    unsafe extern "C" fn(*mut Ssl, *const c_char, *mut c_char, c_uint, *mut u8, c_uint) -> c_uint;
#[cfg(test)]
type ServerPsk = unsafe extern "C" fn(*mut Ssl, *const c_char, *mut u8, c_uint) -> c_uint;

extern "C" {
    pub(super) fn ERR_clear_error();
    pub(super) fn DTLS_client_method() -> *const SslMethod;
    pub(super) fn SSL_CTX_new(method: *const SslMethod) -> *mut SslCtx;
    pub(super) fn SSL_CTX_free(ctx: *mut SslCtx);
    pub(super) fn SSL_new(ctx: *mut SslCtx) -> *mut Ssl;
    pub(super) fn SSL_free(ssl: *mut Ssl);
    pub(super) fn SSL_set_cipher_list(ssl: *mut Ssl, list: *const c_char) -> c_int;
    pub(super) fn SSL_set_psk_client_callback(ssl: *mut Ssl, callback: ClientPsk);
    pub(super) fn SSL_set_bio(ssl: *mut Ssl, read: *mut Bio, write: *mut Bio);
    pub(super) fn SSL_connect(ssl: *mut Ssl) -> c_int;
    pub(super) fn SSL_ctrl(ssl: *mut Ssl, cmd: c_int, arg: c_long, ptr: *mut c_void) -> c_long;
    pub(super) fn SSL_get_error(ssl: *const Ssl, result: c_int) -> c_int;
    pub(super) fn SSL_write(ssl: *mut Ssl, buf: *const c_void, size: c_int) -> c_int;
    pub(super) fn SSL_shutdown(ssl: *mut Ssl) -> c_int;
    pub(super) fn BIO_new_dgram(fd: c_int, close_flag: c_int) -> *mut Bio;
    pub(super) fn BIO_ctrl(bio: *mut Bio, cmd: c_int, arg: c_long, ptr: *mut c_void) -> c_long;
    pub(super) fn BIO_ADDR_new() -> *mut BioAddr;
    pub(super) fn BIO_ADDR_free(addr: *mut BioAddr);

    #[cfg(test)]
    pub(super) fn DTLS_server_method() -> *const SslMethod;
    #[cfg(test)]
    pub(super) fn SSL_set_psk_server_callback(ssl: *mut Ssl, callback: ServerPsk);
    #[cfg(test)]
    pub(super) fn SSL_accept(ssl: *mut Ssl) -> c_int;
    #[cfg(test)]
    pub(super) fn SSL_read(ssl: *mut Ssl, buf: *mut c_void, size: c_int) -> c_int;
}
