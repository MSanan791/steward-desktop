//! The Win32 calls under test, declared directly: known folders and drive letters.

use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

#[repr(C)]
pub struct Guid(u32, u16, u16, [u8; 8]);

pub const DESKTOP: Guid = Guid(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]);
pub const DOCUMENTS: Guid = Guid(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]);
pub const DOWNLOADS: Guid = Guid(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B]);
pub const MUSIC: Guid = Guid(0x4BD8D571, 0x6D19, 0x48D3, [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43]);
pub const PICTURES: Guid = Guid(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB]);
pub const VIDEOS: Guid = Guid(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC]);

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
}

pub fn known_folder(id: &Guid) -> io::Result<PathBuf> {
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: `id` and `raw` are valid for the call; a null token means the current user.
    let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw) };
    let path = if result >= 0 {
        // SAFETY: on success `raw` is a NUL-terminated UTF-16 string.
        let units = unsafe {
            let mut len = 0;
            while *raw.add(len) != 0 {
                len += 1;
            }
            std::slice::from_raw_parts(raw, len)
        };
        Ok(PathBuf::from(OsString::from_wide(units)))
    } else {
        Err(io::Error::other(format!("SHGetKnownFolderPath: HRESULT {result:#010x}")))
    };
    // SAFETY: the API requires freeing `raw` whether or not it succeeded; null is allowed.
    unsafe { CoTaskMemFree(raw.cast()) };
    path
}

pub fn drive_letters() -> Vec<char> {
    // SAFETY: takes no arguments and only returns a bitmask.
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z').enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, c)| c).collect()
}
