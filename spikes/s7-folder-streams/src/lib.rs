//! The Win32 calls the proof needs beyond `std::fs`: what a volume supports,
//! a folder's file ID (the key the fallback would use), and a write that keeps
//! the modified time. Streams themselves need nothing extra: `std::fs` opens `folder:name`.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

/// `FILE_NAMED_STREAMS` from `GetVolumeInformationW`.
pub const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
/// `FILE_FLAG_BACKUP_SEMANTICS`, needed to open a folder.
pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

#[repr(C)]
#[derive(Default)]
struct FileTime(u32, u32);

#[repr(C)]
#[derive(Default)]
struct ByHandleFileInformation {
    attributes: u32,
    created: FileTime,
    accessed: FileTime,
    written: FileTime,
    volume_serial: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetVolumeInformationW(
        root: *const u16,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        fs_name: *mut u16,
        fs_name_len: u32,
    ) -> i32;
    fn GetFileInformationByHandle(file: *mut c_void, info: *mut ByHandleFileInformation) -> i32;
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

/// The root of the volume or share that holds `path`, such as `C:\` or `\\server\share\`.
pub fn root(path: &Path) -> PathBuf {
    path.ancestors().last().unwrap().to_path_buf()
}

/// The file system's name (`NTFS`, `FAT32`, ...) and its flags, for the volume holding `path`.
pub fn volume(path: &Path) -> io::Result<(String, u32)> {
    let root: Vec<u16> = root(path).as_os_str().encode_wide().chain([0]).collect();
    let (mut flags, mut name) = (0u32, [0u16; 64]);
    // SAFETY: `root` is NUL-terminated; `name` and `flags` outlive the call and
    // their sizes are passed; the other outputs are optional and given as null.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Ok((String::from_utf16_lossy(&name[..len]), flags))
}

/// Volume serial number and 64-bit file index of a file or folder.
pub fn file_id(path: &Path) -> io::Result<(u32, u64)> {
    let file = OpenOptions::new()
        .access_mode(0) // attributes only: works on folders the user cannot read
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = ByHandleFileInformation::default();
    // SAFETY: the handle is open for the whole call and `info` is a writable struct of the right layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((info.volume_serial, u64::from(info.index_high) << 32 | u64::from(info.index_low)))
}
