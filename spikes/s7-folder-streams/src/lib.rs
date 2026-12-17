//! The Win32 calls the proof needs beyond `std::fs`: what a volume supports,
//! the keys the database would use (file ID and volume-relative path), and a
//! write that keeps the modified time. Streams themselves need nothing extra:
//! `std::fs` opens `folder:name`.
//!
//! Every query opens the item itself, not its link target, and asks through
//! that handle, so a mount point or junction answers for the item's own volume.

use std::ffi::{OsString, c_void};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

/// `FILE_NAMED_STREAMS` from `GetVolumeInformationByHandleW`.
pub const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
/// `FILE_FLAG_BACKUP_SEMANTICS`, needed to open a folder.
pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_ID_INFO_CLASS: i32 = 18; // FileIdInfo in FILE_INFO_BY_HANDLE_CLASS
const VOLUME_NAME_NONE: u32 = 0x4;

#[repr(C)]
struct FileTime(u32, u32);

#[repr(C)]
#[derive(Default)]
struct FileIdInfo {
    volume_serial: u64,
    id: [u8; 16],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetVolumeInformationByHandleW(
        file: *mut c_void,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        fs_name: *mut u16,
        fs_name_len: u32,
    ) -> i32;
    fn GetFileInformationByHandleEx(file: *mut c_void, class: i32, info: *mut c_void, size: u32) -> i32;
    fn GetFinalPathNameByHandleW(file: *mut c_void, path: *mut u16, len: u32, flags: u32) -> u32;
    fn SetFileTime(file: *mut c_void, created: *const FileTime, accessed: *const FileTime, written: *const FileTime) -> i32;
}

/// Replaces the stream at `path` with `contents` without changing the last-write
/// time of the file or folder it belongs to.
pub fn write_keeping_modified(path: &Path, contents: &[u8]) -> io::Result<()> {
    // Truncated by `set_len` below, once the handle can no longer touch the time.
    let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    // All bits set: writes through this handle leave the last-write time alone (SetFileTime docs).
    let keep = FileTime(u32::MAX, u32::MAX);
    // SAFETY: the handle is open for the whole call; `keep` outlives it; null means "not this time".
    if unsafe { SetFileTime(file.as_raw_handle(), std::ptr::null(), std::ptr::null(), &keep) } == 0 {
        return Err(io::Error::last_os_error());
    }
    file.set_len(0)?;
    file.write_all(contents)
}

/// Opens the item itself (a junction, not its target) to read its attributes.
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The file system's name (`NTFS`, `FAT32`, ...), its flags and its 32-bit
/// serial number, for the volume holding `path`.
pub fn volume(path: &Path) -> io::Result<(String, u32, u32)> {
    let file = open(path)?;
    let (mut flags, mut serial, mut name) = (0u32, 0u32, [0u16; 64]);
    // SAFETY: the handle is open for the whole call; the outputs outlive it
    // and `name`'s length is passed; the other outputs are optional and given as null.
    check(unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    })?;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Ok((String::from_utf16_lossy(&name[..len]), flags, serial))
}

/// The 64-bit volume serial number and 128-bit file ID from `FILE_ID_INFO`.
/// FAT32 and exFAT refuse this with `ERROR_INVALID_PARAMETER`.
pub fn file_id(path: &Path) -> io::Result<(u64, u128)> {
    let file = open(path)?;
    let mut info = FileIdInfo::default();
    // SAFETY: the handle is open for the whole call; `info` is a writable
    // FILE_ID_INFO (u64 then 16 bytes) and its size is passed.
    check(unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FILE_ID_INFO_CLASS,
            (&raw mut info).cast(),
            size_of::<FileIdInfo>() as u32,
        )
    })?;
    Ok((info.volume_serial, u128::from_le_bytes(info.id)))
}

/// The item's path without its drive or share, such as `\photos\2026`.
pub fn volume_relative_path(path: &Path) -> io::Result<PathBuf> {
    let file = open(path)?;
    let mut buffer = [0u16; 1024];
    // SAFETY: the handle is open for the whole call; `buffer` outlives it and its length is passed.
    let len = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), buffer.len() as u32, VOLUME_NAME_NONE)
    } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= buffer.len() {
        return Err(io::Error::other("path longer than the spike's buffer"));
    }
    Ok(OsString::from_wide(&buffer[..len]).into())
}
