use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

pub(crate) fn executable() -> Option<PathBuf> {
    let mut buffer = vec![0_u16; 260];
    loop {
        // A short buffer returns the required size including the terminator.
        let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
        if length == 0 {
            return None;
        }
        if (length as usize) < buffer.len() {
            let system = PathBuf::from(OsString::from_wide(&buffer[..length as usize]));
            return Some(system.join("WindowsPowerShell/v1.0/powershell.exe"));
        }
        buffer.resize(length as usize, 0);
    }
}
