//! Known folders and drives are compared with what Windows reports through a
//! different route (the Explorer shell object, WMI). Attribute and junction
//! tests work in their own new folder under Cargo's target directory.

use s3_no_replace_move::move_no_replace;
use s8_windows_places as win;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const REPARSE_POINT: u32 = 0x400;

fn powershell(script: &str) -> Vec<String> {
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}");
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

fn fresh(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

fn run(program: &str, args: &[&str], paths: &[&Path]) {
    let output = Command::new(program).args(args).args(paths).output().unwrap();
    assert!(output.status.success(), "{program} {args:?}");
}

/// A folder `real` holding one file, and a junction `link` that points at it.
fn with_junction(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = fresh(name);
    let (real, link) = (root.join("real"), root.join("link"));
    fs::create_dir(&real).unwrap();
    fs::write(real.join("inside"), "data").unwrap();
    run("cmd", &["/c", "mklink", "/J"], &[&link, &real]);
    (root, real, link)
}

#[test]
fn known_folders_match_the_explorer_shell() {
    let explorer = powershell(
        "$s = New-Object -ComObject Shell.Application; \
         'Desktop','Personal','Downloads','My Music','My Pictures','My Video' | \
         ForEach-Object { $s.NameSpace(\"shell:$_\").Self.Path }",
    );
    let ours: Vec<String> =
        [win::DESKTOP, win::DOCUMENTS, win::DOWNLOADS, win::MUSIC, win::PICTURES, win::VIDEOS]
            .iter()
            .map(|id| win::known_folder(id).unwrap().to_str().unwrap().to_string())
            .collect();
    assert_eq!(ours, explorer);
}

#[test]
fn drive_letters_match_wmi() {
    let wmi: Vec<char> = powershell("(Get-CimInstance Win32_LogicalDisk).DeviceID")
        .iter()
        .map(|id| id.chars().next().unwrap())
        .collect();
    assert!(!wmi.is_empty());
    assert_eq!(win::drive_letters(), wmi);
}

#[test]
fn hidden_is_an_attribute() {
    let file = fresh("hidden").join("plain-name.txt");
    fs::write(&file, "").unwrap();
    assert_eq!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);
    run("attrib", &["+h"], &[&file]);
    assert_ne!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);
}

#[test]
fn a_leading_dot_does_not_make_a_file_hidden() {
    let file = fresh("dotfile").join(".gitignore");
    fs::write(&file, "").unwrap();
    assert_eq!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);
}

#[test]
fn system_is_a_separate_attribute() {
    let file = fresh("system").join("file");
    fs::write(&file, "").unwrap();
    run("attrib", &["+s"], &[&file]);
    let attributes = fs::metadata(&file).unwrap().file_attributes();
    assert_ne!(attributes & SYSTEM, 0);
    assert_eq!(attributes & HIDDEN, 0);
    run("attrib", &["-s"], &[&file]);
}

#[test]
fn a_listing_still_returns_hidden_files() {
    let dir = fresh("hidden_listing");
    let file = dir.join("secret");
    fs::write(&file, "").unwrap();
    run("attrib", &["+h"], &[&file]);
    let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["secret"]);
}

#[test]
fn is_dir_follows_a_junction() {
    let (_root, _real, link) = with_junction("junction_is_dir");
    assert!(link.is_dir());
}

#[test]
fn symlink_metadata_identifies_a_junction() {
    let (_root, real, link) = with_junction("junction_identify");
    let metadata = fs::symlink_metadata(&link).unwrap();
    assert!(metadata.file_type().is_symlink());
    assert!(!metadata.is_dir());
    assert_ne!(metadata.file_attributes() & REPARSE_POINT, 0);
    assert!(!fs::symlink_metadata(&real).unwrap().file_type().is_symlink());
}

fn count_files(dir: &Path, is_folder: &dyn Fn(&fs::DirEntry) -> bool) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap())
        .map(|entry| match (is_folder(&entry), entry.file_type().unwrap().is_symlink()) {
            (true, _) => count_files(&entry.path(), is_folder),
            (false, true) => 0,
            (false, false) => 1,
        })
        .sum()
}

#[test]
fn a_walk_using_is_dir_counts_the_same_file_twice() {
    let (root, _real, _link) = with_junction("junction_walk_naive");
    assert_eq!(count_files(&root, &|e| e.path().is_dir()), 2);
}

#[test]
fn a_walk_using_the_entry_type_counts_it_once() {
    let (root, _real, _link) = with_junction("junction_walk_safe");
    assert_eq!(count_files(&root, &|e| e.file_type().unwrap().is_dir()), 1);
}

#[test]
fn moving_a_junction_moves_the_link_only() {
    let (root, real, link) = with_junction("junction_move");
    let moved = root.join("moved");
    move_no_replace(&link, &moved).unwrap();
    assert!(fs::symlink_metadata(&moved).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(&link).is_err());
    assert_eq!(fs::read_to_string(real.join("inside")).unwrap(), "data");
}

#[test]
fn removing_a_junction_leaves_its_target() {
    let (_root, real, link) = with_junction("junction_remove");
    fs::remove_dir(&link).unwrap();
    assert_eq!(fs::read_to_string(real.join("inside")).unwrap(), "data");
}

#[test]
fn remove_dir_all_on_a_parent_does_not_reach_through_a_junction() {
    let root = fresh("junction_remove_all");
    let (outside, doomed) = (root.join("outside"), root.join("doomed"));
    fs::create_dir(&outside).unwrap();
    fs::create_dir(&doomed).unwrap();
    fs::write(outside.join("keep"), "data").unwrap();
    run("cmd", &["/c", "mklink", "/J"], &[&doomed.join("link"), &outside]);
    fs::remove_dir_all(&doomed).unwrap();
    assert!(!doomed.exists());
    assert_eq!(fs::read_to_string(outside.join("keep")).unwrap(), "data");
}
