//! A folder's style kept in a named stream on the folder itself. See ADR 0008.
//! The NTFS tests run anywhere, on fixture folders under the target folder.
//! The ignored ones need Windows Sandbox: run-in-sandbox.ps1 makes a FAT32 and
//! an exFAT volume and a loopback share, then runs all tests with --include-ignored.

use s7_folder_streams::*;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn fresh_in(base: &Path, name: &str) -> PathBuf {
    let dir = base.join("s7").join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A fixture folder on NTFS: the target folder, or the Sandbox's work folder.
fn fresh(name: &str) -> PathBuf {
    let base = std::env::var_os("S7_NTFS").map_or(PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    fresh_in(&base, name)
}

/// A volume or share that run-in-sandbox.ps1 made.
fn sandbox(var: &str) -> PathBuf {
    assert_eq!(
        std::env::var("USERNAME").as_deref(),
        Ok("WDAGUtilityAccount"),
        "this test runs only through run-in-sandbox.ps1"
    );
    PathBuf::from(std::env::var(var).unwrap())
}

/// The folder's style stream: `folder:steward.style`.
fn style(dir: &Path) -> PathBuf {
    let mut path = OsString::from(dir);
    path.push(":steward.style");
    path.into()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Write, read, replace and remove a style on `dir`, the only entry in its parent.
fn round_trip(dir: &Path) {
    let parent = dir.parent().unwrap();
    fs::write(style(dir), "color=blue").unwrap();
    assert_eq!(read(&style(dir)), "color=blue");
    fs::write(style(dir), "red").unwrap();
    assert_eq!(read(&style(dir)), "red", "a write replaces the stream");
    assert!(names(dir).is_empty(), "a stream is not a child of the folder");
    assert_eq!(names(parent), [dir.file_name().unwrap().to_str().unwrap()]);
    fs::remove_file(style(dir)).unwrap();
    assert_eq!(fs::read(style(dir)).unwrap_err().kind(), ErrorKind::NotFound);
    assert!(dir.is_dir(), "removing the stream leaves the folder");
}

/// Renames `dir` into a new sibling folder and returns its new path.
fn move_into_sibling(dir: &Path) -> PathBuf {
    let other = dir.parent().unwrap().join("other");
    fs::create_dir(&other).unwrap();
    let moved = other.join(dir.file_name().unwrap());
    fs::rename(dir, &moved).unwrap();
    moved
}

#[test]
fn ntfs_reports_named_streams() {
    let (name, flags) = volume(&fresh("volume")).unwrap();
    assert_eq!(name, "NTFS");
    assert_ne!(flags & FILE_NAMED_STREAMS, 0);
}

#[test]
fn a_style_is_written_read_replaced_and_removed() {
    let dir = fresh("round_trip").join("styled");
    fs::create_dir(&dir).unwrap();
    round_trip(&dir);
}

#[test]
fn the_style_and_file_id_follow_the_folder_through_rename_and_move() {
    let base = fresh("follow");
    let dir = base.join("a");
    fs::create_dir(&dir).unwrap();
    fs::write(style(&dir), "blue").unwrap();
    let id = file_id(&dir).unwrap();
    fs::rename(&dir, base.join("b")).unwrap();
    let moved = move_into_sibling(&base.join("b"));
    assert_eq!(read(&style(&moved)), "blue");
    assert_eq!(file_id(&moved).unwrap(), id);
}

/// Explorer sets this attribute on folders it customises, such as Documents.
#[test]
fn a_read_only_folder_refuses_a_style() {
    let dir = fresh("read_only").join("styled");
    fs::create_dir(&dir).unwrap();
    let original = fs::metadata(&dir).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&dir, read_only).unwrap();
    let error = fs::write(style(&dir), "blue").unwrap_err();
    let kept = write_keeping_modified(&style(&dir), b"blue").unwrap_err();
    fs::set_permissions(&dir, original).unwrap();
    assert_eq!(error.raw_os_error(), Some(5), "ERROR_ACCESS_DENIED");
    assert_eq!(kept.raw_os_error(), Some(5));
    assert_eq!(fs::read(style(&dir)).unwrap_err().kind(), ErrorKind::NotFound);
}

fn modified(dir: &Path) -> SystemTime {
    fs::metadata(dir).unwrap().modified().unwrap()
}

/// Sets the folder's modified time to 2001 and returns it.
fn set_old_modified(dir: &Path) -> SystemTime {
    let old = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let folder = OpenOptions::new()
        .access_mode(0x100) // FILE_WRITE_ATTRIBUTES
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
        .unwrap();
    folder.set_modified(old).unwrap();
    old
}

#[test]
fn a_plain_write_changes_the_folder_modified_time_and_a_kept_write_does_not() {
    let dir = fresh("modified").join("styled");
    fs::create_dir(&dir).unwrap();
    let old = set_old_modified(&dir);
    write_keeping_modified(&style(&dir), b"color=blue").unwrap();
    write_keeping_modified(&style(&dir), b"red").unwrap();
    assert_eq!(read(&style(&dir)), "red", "a kept write replaces the stream");
    assert_eq!(modified(&dir), old);
    fs::write(style(&dir), "green").unwrap();
    assert_ne!(modified(&dir), old, "control: a plain write changes it");
    let old = set_old_modified(&dir);
    fs::remove_file(style(&dir)).unwrap();
    assert_eq!(modified(&dir), old, "removing the stream leaves the time");
}

#[test]
#[ignore = "needs Windows Sandbox: run-in-sandbox.ps1"]
fn the_style_and_file_id_survive_the_recycle_bin_and_restore() {
    sandbox("S7_NTFS");
    let dir = fresh("bin").join("styled");
    fs::create_dir(&dir).unwrap();
    fs::write(style(&dir), "blue").unwrap();
    let id = file_id(&dir).unwrap();
    let item = s4_recycle_bin::trash(&dir).unwrap();
    assert_eq!(read(&style(&item.recycled)), "blue");
    s4_recycle_bin::restore(&item).unwrap();
    assert_eq!(read(&style(&dir)), "blue");
    assert_eq!(file_id(&dir).unwrap(), id, "the file ID survives too");
}

/// On a volume without named streams: the write fails, leaves nothing behind,
/// and the folder's file ID changes when it moves to another folder.
/// The volume's flags say so before any write is tried.
fn no_streams(var: &str, file_system: &str) {
    let base = fresh_in(&sandbox(var), "no_streams");
    let dir = base.join("styled");
    fs::create_dir(&dir).unwrap();
    let (name, flags) = volume(&dir).unwrap();
    assert_eq!(name, file_system);
    assert_eq!(flags & FILE_NAMED_STREAMS, 0);
    let error = fs::write(style(&dir), "blue").unwrap_err();
    assert_eq!(error.raw_os_error(), Some(123), "ERROR_INVALID_NAME");
    assert_eq!(names(&base), ["styled"]);
    assert!(names(&dir).is_empty());
    let id = file_id(&dir).unwrap();
    let moved = move_into_sibling(&dir);
    assert_ne!(file_id(&moved).unwrap(), id, "FAT derives the ID from where the entry is");
}

#[test]
#[ignore = "needs Windows Sandbox: run-in-sandbox.ps1"]
fn fat32_has_no_streams() {
    no_streams("S7_FAT32", "FAT32");
}

#[test]
#[ignore = "needs Windows Sandbox: run-in-sandbox.ps1"]
fn exfat_has_no_streams() {
    no_streams("S7_EXFAT", "exFAT");
}

#[test]
#[ignore = "needs Windows Sandbox: run-in-sandbox.ps1"]
fn a_share_backed_by_ntfs_carries_the_style() {
    let dir = fresh_in(&sandbox("S7_SHARE"), "share").join("styled");
    fs::create_dir(&dir).unwrap();
    let (name, flags) = volume(&dir).unwrap();
    assert_eq!(name, "NTFS");
    assert_ne!(flags & FILE_NAMED_STREAMS, 0);
    round_trip(&dir);
    fs::write(style(&dir), "blue").unwrap();
    let id = file_id(&dir).unwrap();
    let moved = move_into_sibling(&dir);
    assert_eq!(read(&style(&moved)), "blue");
    assert_eq!(file_id(&moved).unwrap(), id, "a loopback share passes NTFS's ID through");
}
