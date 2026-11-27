#![cfg_attr(windows, windows_subsystem = "windows")]

/// The production UI and its dependencies can be developed after this small
/// binary has established that USER32, the native linker and the desktop work.
#[cfg(windows)]
fn main() {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(window: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let text: Vec<u16> = "The Windows Rust toolchain works. Close this window to continue."
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let title: Vec<u16> = "Lightshow · Diagnostic Windows"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let result = unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x40) };
    if result == 0 {
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Build this diagnostic for Windows.");
    std::process::exit(1);
}
