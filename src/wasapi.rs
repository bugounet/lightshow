//! Core Audio shared-mode capture. COM pointers never leave the owning thread.
use std::{ffi::c_void, mem, ptr, slice};

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub input: bool,
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const ENUM_CLASS: Guid = Guid(
    0xbcde0395,
    0xe52f,
    0x467c,
    [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
);
const ENUM: Guid = Guid(
    0xa95664d2,
    0x9614,
    0x4f35,
    [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
);
const AUDIO: Guid = Guid(
    0x1cb9ad4c,
    0xdbfa,
    0x4c32,
    [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2],
);
const CAPTURE: Guid = Guid(
    0xc8adbd64,
    0xe71e,
    0x48a0,
    [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17],
);
#[repr(C)]
struct PropertyKey(Guid, u32);
const FRIENDLY: PropertyKey = PropertyKey(
    Guid(
        0xa45c254e,
        0xdf1c,
        0x4efd,
        [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0],
    ),
    14,
);
// PROPVARIANT must be large enough for a counted array with an aligned pointer.
#[repr(C, align(8))]
struct Variant([u8; 24]);
impl Variant {
    unsafe fn string_value(&self) -> Option<String> {
        const VT_LPWSTR: u16 = 31;
        if u16::from_le_bytes([self.0[0], self.0[1]]) != VT_LPWSTR {
            return None;
        }
        let text = unsafe { ptr::read_unaligned(self.0.as_ptr().add(8).cast::<*const u16>()) };
        (!text.is_null()).then(|| unsafe { wide(text) })
    }
}
type P = *mut c_void;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: P, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(class: &Guid, outer: P, ctx: u32, iid: &Guid, out: *mut P) -> i32;
    fn CoTaskMemFree(p: P);
    fn PropVariantClear(p: &mut Variant) -> i32;
}
struct Apartment(bool);
impl Apartment {
    fn new() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(ptr::null_mut(), 0) };
        if hr == 0x80010106u32 as i32 {
            return Ok(Self(false));
        } // already STA
        check(hr, tr!("Initialize COM", "Initialisation COM"))?;
        Ok(Self(true))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
fn check(hr: i32, stage: &str) -> Result<(), String> {
    if hr >= 0 {
        return Ok(());
    }
    let detail = match hr as u32 {
        0x80070490 => tr!("no device available", "aucun périphérique disponible"),
        0x88890004 => tr!("device unplugged or disabled", "périphérique débranché ou désactivé"),
        0x8889000a => tr!("device in use in exclusive mode", "périphérique occupé en mode exclusif"),
        0x80070005 => tr!("access denied by Windows", "accès refusé par Windows"),
        _ => tr!("WASAPI error", "erreur WASAPI"),
    };
    Err(format!("{stage} · {detail} (0x{:08X})", hr as u32))
}
struct Com(P);
impl Com {
    fn get(stage: &str, f: impl FnOnce(*mut P) -> i32) -> Result<Self, String> {
        let mut p = ptr::null_mut();
        check(f(&mut p), stage)?;
        if p.is_null() {
            return Err(tr_format!("{stage} · interface missing", "{stage} · interface absente"));
        }
        Ok(Self(p))
    }
    // The slot and signature at each call site match the Windows SDK interface.
    unsafe fn method<F: Copy>(&self, slot: usize) -> F {
        let entry = unsafe { *(*(self.0 as *const *const P)).add(slot) };
        unsafe { mem::transmute_copy(&entry) }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        let release: unsafe extern "system" fn(P) -> u32 = unsafe { self.method(2) };
        unsafe { release(self.0) };
    }
}
fn enumerator() -> Result<Com, String> {
    Com::get(tr!("Audio devices", "Périphériques audio"), |p| unsafe {
        CoCreateInstance(&ENUM_CLASS, ptr::null_mut(), 1, &ENUM, p)
    })
}
unsafe fn wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 {
        n += 1
    }
    String::from_utf16_lossy(unsafe { slice::from_raw_parts(p, n) })
}
fn describe(d: &Com, input: bool) -> Result<Device, String> {
    unsafe {
        let get_id: extern "system" fn(P, *mut *mut u16) -> i32 = d.method(5);
        let mut w = ptr::null_mut();
        check(get_id(d.0, &mut w), tr!("Audio device ID", "Identifiant audio"))?;
        let id = wide(w);
        CoTaskMemFree(w.cast());
        let open: extern "system" fn(P, u32, *mut P) -> i32 = d.method(4);
        let store = Com::get(tr!("Device name", "Nom du périphérique"), |p| open(d.0, 0, p))?;
        let value: extern "system" fn(P, &PropertyKey, &mut Variant) -> i32 = store.method(5);
        let mut v = Variant([0; 24]);
        let name = if value(store.0, &FRIENDLY, &mut v) >= 0 {
            v.string_value().unwrap_or_else(|| id.clone())
        } else {
            id.clone()
        };
        PropVariantClear(&mut v);
        Ok(Device { id, name, input })
    }
}

pub fn devices() -> Result<Vec<Device>, String> {
    let _apartment = Apartment::new()?;
    let e = enumerator()?;
    let mut devices = Vec::new();
    unsafe {
        let enumerate: extern "system" fn(P, i32, u32, *mut P) -> i32 = e.method(3);
        for flow in 0..2 {
            let collection = Com::get(tr!("Device list", "Liste des périphériques"), |p| enumerate(e.0, flow, 1, p))?;
            let count: extern "system" fn(P, *mut u32) -> i32 = collection.method(3);
            let item: extern "system" fn(P, u32, *mut P) -> i32 = collection.method(4);
            let mut n = 0;
            check(count(collection.0, &mut n), tr!("Device count", "Nombre de périphériques"))?;
            for i in 0..n {
                if let Ok(dev) = Com::get(tr!("Device", "Périphérique"), |p| item(collection.0, i, p)) {
                    if let Ok(d) = describe(&dev, flow == 1) {
                        devices.push(d)
                    }
                }
            }
        }
    }
    Ok(devices)
}

struct TaskMemory(P);
impl Drop for TaskMemory {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(self.0) }
    }
}
struct Format {
    stride: usize,
    channels: usize,
    bytes: usize,
    rate: f64,
    float: bool,
}
impl Format {
    unsafe fn from_wave(p: P) -> Result<Self, String> {
        let p = p.cast::<u8>();
        let u16_at = |i| unsafe { ptr::read_unaligned(p.add(i).cast::<u16>()) };
        let u32_at = |i| unsafe { ptr::read_unaligned(p.add(i).cast::<u32>()) };
        let tag = match u16_at(0) {
            0xfffe if u16_at(16) >= 22 => u32_at(24),
            n => u32::from(n),
        };
        let channels = u16_at(2) as usize;
        let rate = u32_at(4) as f64;
        let stride = u16_at(12) as usize;
        let bits = u16_at(14);
        let bytes = bits as usize / 8;
        if rate < 1.0
            || channels == 0
            || stride < channels * bytes
            || !matches!((tag, bits), (3, 32 | 64) | (1, 8 | 16 | 24 | 32))
        {
            return Err(tr_format!("Unsupported audio format ({tag}, {bits} bits)", "Format audio non pris en charge ({tag}, {bits} bits)"
            ));
        }
        Ok(Self {
            stride,
            channels,
            bytes,
            rate,
            float: tag == 3,
        })
    }
    fn sample(&self, b: &[u8]) -> f32 {
        match (self.float, self.bytes) {
            (true, 4) => f32::from_le_bytes(b.try_into().unwrap()),
            (true, 8) => f64::from_le_bytes(b.try_into().unwrap()) as f32,
            (_, 1) => (b[0] as f32 - 128.0) / 128.0,
            (_, 2) => i16::from_le_bytes(b.try_into().unwrap()) as f32 / 32768.0,
            (_, 3) => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2147483648.0,
            (_, 4) => i32::from_le_bytes(b.try_into().unwrap()) as f32 / 2147483648.0,
            _ => 0.,
        }
    }
}
pub struct Capture {
    low_pass: Vec<[f32; 2]>,
    low_pass_step: [f32; 2],
    capture: Com,
    client: Com,
    format: Format,
    _apartment: Apartment,
}
impl Capture {
    pub fn open(id: Option<&str>, input: bool) -> Result<Self, String> {
        let apartment = Apartment::new()?;
        let e = enumerator()?;
        unsafe {
            let d = if let Some(id) = id {
                let get: extern "system" fn(P, *const u16, *mut P) -> i32 = e.method(5);
                let id: Vec<u16> = id.encode_utf16().chain([0]).collect();
                Com::get(tr!("Selected device", "Périphérique sélectionné"), |p| get(e.0, id.as_ptr(), p))?
            } else {
                let default: extern "system" fn(P, i32, i32, *mut P) -> i32 = e.method(4);
                Com::get(tr!("Default device", "Périphérique par défaut"), |p| {
                    default(e.0, i32::from(input), 1, p)
                })?
            };
            let activate: extern "system" fn(P, &Guid, u32, P, *mut P) -> i32 = d.method(3);
            let client = Com::get(tr!("Open audio client", "Ouverture audio"), |p| {
                activate(d.0, &AUDIO, 23, ptr::null_mut(), p)
            })?;
            let mix: extern "system" fn(P, *mut P) -> i32 = client.method(8);
            let mut raw = ptr::null_mut();
            check(mix(client.0, &mut raw), tr!("Audio format", "Format audio"))?;
            let wave = TaskMemory(raw);
            let format = Format::from_wave(wave.0)?;
            let init: extern "system" fn(P, i32, u32, i64, i64, P, *const Guid) -> i32 =
                client.method(3);
            check(
                init(
                    client.0,
                    0,
                    if input { 0 } else { 0x20000 },
                    300000,
                    0,
                    wave.0,
                    ptr::null(),
                ),
                tr!("Shared capture", "Capture partagée"),
            )?;
            let get_service: extern "system" fn(P, &Guid, *mut P) -> i32 = client.method(14);
            let capture = Com::get(tr!("Capture service", "Service de capture"), |p| get_service(client.0, &CAPTURE, p))?;
            let start: extern "system" fn(P) -> i32 = client.method(10);
            check(start(client.0), tr!("Start audio", "Démarrage audio"))?;
            Ok(Self {
                low_pass: vec![[0.; 2]; format.channels],
                low_pass_step: [150., 1800.]
                    .map(|hz| (1. - (-std::f64::consts::TAU * hz / format.rate).exp()) as f32),
                client,
                capture,
                format,
                _apartment: apartment,
            })
        }
    }
    pub fn rate(&self) -> f64 {
        self.format.rate
    }
    /// Consume one shared-mode packet, measuring channel energy without phase cancellation.
    pub fn pump(
        &mut self,
        bands: bool,
        mut consume: impl FnMut(f32, [f32; 3]),
    ) -> Result<bool, String> {
        unsafe {
            let next: extern "system" fn(P, *mut u32) -> i32 = self.capture.method(5);
            let mut n = 0;
            check(next(self.capture.0, &mut n), tr!("Read device", "Lecture du périphérique"))?;
            if n == 0 {
                return Ok(false);
            }
            let get: extern "system" fn(
                P,
                *mut *mut u8,
                *mut u32,
                *mut u32,
                *mut u64,
                *mut u64,
            ) -> i32 = self.capture.method(3);
            let mut p = ptr::null_mut();
            let mut flags = 0;
            check(
                get(
                    self.capture.0,
                    &mut p,
                    &mut n,
                    &mut flags,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ),
                tr!("Capture buffer", "Tampon de capture"),
            )?;
            if flags & 2 != 0 || p.is_null() {
                self.low_pass.fill([0.; 2]);
                for _ in 0..n {
                    consume(0., [0.; 3])
                }
            } else {
                let f = &self.format;
                for frame in slice::from_raw_parts(p, n as usize * f.stride).chunks_exact(f.stride)
                {
                    let mut energy = 0.;
                    let mut attack_energy = [0.; 3];
                    for (sample, low) in frame[..f.channels * f.bytes]
                        .chunks_exact(f.bytes)
                        .zip(&mut self.low_pass)
                    {
                        let sample = f.sample(sample).clamp(-1., 1.);
                        energy += sample * sample;
                        if bands {
                            for (state, step) in low.iter_mut().zip(self.low_pass_step) {
                                *state += step * (sample - *state);
                            }
                            for (energy, value) in attack_energy.iter_mut().zip([
                                low[0],
                                low[1] - low[0],
                                sample - low[1],
                            ]) {
                                *energy += value * value;
                            }
                        }
                    }
                    consume(
                        energy / f.channels as f32,
                        attack_energy.map(|e| e / f.channels as f32),
                    );
                }
            }
            let release: extern "system" fn(P, u32) -> i32 = self.capture.method(4);
            check(release(self.capture.0, n), tr!("Release buffer", "Libération du tampon"))?;
            Ok(true)
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let stop: extern "system" fn(P) -> i32 = self.client.method(11);
            stop(self.client.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_scalar_wide_string_properties() {
        let name = [0x44u16, 0x4a, 0];
        let mut value = Variant([0; 24]);
        unsafe { ptr::write_unaligned(value.0.as_mut_ptr().add(8).cast(), name.as_ptr()) };
        for kind in [0x101fu16, 0x401f, 0, 3] {
            value.0[..2].copy_from_slice(&kind.to_le_bytes());
            assert_eq!(unsafe { value.string_value() }, None);
        }
        value.0[..2].copy_from_slice(&31u16.to_le_bytes());
        assert_eq!(unsafe { value.string_value() }.as_deref(), Some("DJ"));
    }
}
