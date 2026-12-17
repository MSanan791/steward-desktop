//! These tests delete files through the shell and change a Recycle Bin policy.
//! They refuse to run anywhere except Windows Sandbox. See ADR 0006.
//! Run single-threaded: one test changes a user-wide setting.

use s4_recycle_bin::*;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fresh(name: &str) -> PathBuf {
    assert_eq!(
        std::env::var("USERNAME").as_deref(),
        Ok("WDAGUtilityAccount"),
        "these tests run only inside Windows Sandbox"
    );
    let path = Path::new(r"C:\s4-work").join(name);
    fs::create_dir_all(&path).unwrap();
    path
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn run(program: &str, args: &[&str]) {
    let output = Command::new(program).args(args).output().unwrap();
    assert!(output.status.success(), "{program} {args:?}");
}

fn message(result: std::io::Result<Trashed>) -> String {
    result.expect_err("expected an error").to_string()
}

#[test]
fn file_goes_to_the_bin_and_comes_back_with_its_times() {
    let file = fresh("times").join("report.txt");
    fs::write(&file, "data").unwrap();
    let before = fs::metadata(&file).unwrap();
    let item = trash(&file).unwrap();
    assert!(!file.exists());
    assert_eq!(read(&item.recycled), "data");
    restore(&item).unwrap();
    let after = fs::metadata(&file).unwrap();
    assert_eq!(read(&file), "data");
    assert_eq!(after.created().unwrap(), before.created().unwrap());
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
    assert!(!item.recycled.exists());
    assert!(!info_path(&item.recycled).unwrap().exists());
}

#[test]
fn three_deleted_files_with_the_same_path_restore_by_identity() {
    let file = fresh("same").join("report.txt");
    let items: Vec<Trashed> = ["first", "second", "third"]
        .iter()
        .map(|content| {
            fs::write(&file, content).unwrap();
            trash(&file).unwrap()
        })
        .collect();
    for (index, content) in [(1, "second"), (0, "first"), (2, "third")] {
        restore(&items[index]).unwrap();
        assert_eq!(read(&file), content);
        fs::remove_file(&file).unwrap();
    }
}

#[test]
fn folder_round_trips_with_its_contents() {
    let dir = fresh("folder").join("project");
    fs::create_dir_all(dir.join("nested")).unwrap();
    fs::write(dir.join("nested").join("f"), "data").unwrap();
    let item = trash(&dir).unwrap();
    assert!(!dir.exists());
    restore(&item).unwrap();
    assert_eq!(read(&dir.join("nested").join("f")), "data");
}

#[test]
fn non_ascii_name_round_trips() {
    let file = fresh("unicode").join("résumé اردو 写真.txt");
    fs::write(&file, "data").unwrap();
    let item = trash(&file).unwrap();
    restore(&item).unwrap();
    assert_eq!(read(&file), "data");
}

#[test]
fn hidden_read_only_file_round_trips() {
    let file = fresh("attributes").join("locked.txt");
    fs::write(&file, "data").unwrap();
    let path = file.to_str().unwrap();
    run("attrib", &["+h", "+r", path]);
    let before = fs::metadata(&file).unwrap().file_attributes();
    let item = trash(&file).unwrap();
    restore(&item).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().file_attributes(), before);
    assert_eq!(read(&file), "data");
}

#[test]
fn junction_goes_to_the_bin_without_its_target() {
    let dir = fresh("junction");
    let (real, link) = (dir.join("real"), dir.join("link"));
    fs::create_dir(&real).unwrap();
    fs::write(real.join("keep"), "data").unwrap();
    run("cmd", &["/c", "mklink", "/J", link.to_str().unwrap(), real.to_str().unwrap()]);
    let item = trash(&link).unwrap();
    assert!(fs::symlink_metadata(&link).is_err());
    assert_eq!(read(&real.join("keep")), "data");
    restore(&item).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(read(&link.join("keep")), "data");
}

#[test]
fn restore_never_replaces_a_file_that_took_the_name() {
    let file = fresh("occupied").join("notes.txt");
    fs::write(&file, "old").unwrap();
    let item = trash(&file).unwrap();
    fs::write(&file, "new").unwrap();
    let error = restore(&item).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(183));
    assert_eq!(read(&file), "new");
    assert_eq!(read(&item.recycled), "old");
    assert!(info_path(&item.recycled).unwrap().exists());
    fs::remove_file(&file).unwrap();
    restore(&item).unwrap();
    assert_eq!(read(&file), "old");
}

#[test]
fn restore_fails_cleanly_when_the_original_folder_is_gone() {
    let dir = fresh("parent").join("inner");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("f.txt");
    fs::write(&file, "data").unwrap();
    let item = trash(&file).unwrap();
    fs::remove_dir(&dir).unwrap();
    assert!(restore(&item).is_err());
    assert_eq!(read(&item.recycled), "data");
    assert!(info_path(&item.recycled).unwrap().exists());
}

#[test]
fn restore_fails_cleanly_after_the_entry_was_emptied() {
    let file = fresh("emptied").join("f.txt");
    fs::write(&file, "data").unwrap();
    let item = trash(&file).unwrap();
    fs::remove_file(&item.recycled).unwrap();
    fs::remove_file(info_path(&item.recycled).unwrap()).unwrap();
    assert!(restore(&item).is_err());
    assert!(!file.exists());
}

#[test]
fn restore_refuses_an_entry_that_records_another_origin() {
    let dir = fresh("mismatch");
    let file = dir.join("f.txt");
    fs::write(&file, "data").unwrap();
    let item = trash(&file).unwrap();
    let wrong = Trashed { original: dir.join("other.txt"), recycled: item.recycled.clone() };
    assert!(restore(&wrong).unwrap_err().to_string().contains("different file"));
    assert!(!wrong.original.exists());
    assert_eq!(read(&item.recycled), "data");
}

#[test]
fn verbatim_paths_are_rejected_by_the_shell() {
    let file = fresh("verbatim").join("f.txt");
    fs::write(&file, "data").unwrap();
    let error = message(trash(&fs::canonicalize(&file).unwrap()));
    assert!(error.contains("0x80070057"), "{error}");
    assert_eq!(read(&file), "data");
}

fn dot_pair(name: &str) -> (PathBuf, PathBuf) {
    let plain = fresh(name);
    let verbatim = fs::canonicalize(&plain).unwrap();
    fs::write(verbatim.join("a"), "neighbour").unwrap();
    fs::write(verbatim.join("a."), "the one selected").unwrap();
    (plain, verbatim)
}

#[test]
fn trailing_dot_is_refused_and_nothing_is_touched() {
    let (plain, verbatim) = dot_pair("dot");
    let error = message(trash(&plain.join("a.")));
    assert!(error.contains("Windows resolved the path to"), "{error}");
    assert_eq!(names(&verbatim), ["a", "a."]);
}

#[test]
fn control_without_the_guards_the_neighbour_is_deleted() {
    let (plain, verbatim) = dot_pair("dot-control");
    let item = trash_unguarded(&plain.join("a."), true).expect("reported as success");
    assert_eq!(read(&item.recycled), "neighbour");
    assert_eq!(names(&verbatim), ["a."]);
}

/// A file whose path is over 260 characters, returned without `\\?\`.
fn long_file(name: &str) -> PathBuf {
    let mut dir = fs::canonicalize(fresh(name)).unwrap();
    for _ in 0..6 {
        dir.push("x".repeat(50));
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("f.txt"), "data").unwrap();
    let file = PathBuf::from(dir.join("f.txt").to_str().unwrap().strip_prefix(r"\\?\").unwrap());
    assert!(file.as_os_str().len() > 300);
    file
}

#[test]
fn long_path_is_refused_and_the_file_stays() {
    let file = long_file("long");
    let error = message(trash(&file));
    assert!(error.contains("would delete this permanently"), "{error}");
    assert_eq!(read(&file), "data");
}

/// The nuke warning does not cover this case: Windows deletes without asking.
#[test]
fn control_without_the_guards_a_long_path_is_deleted_permanently() {
    let file = long_file("long-control");
    let error = message(trash_unguarded(&file, true));
    assert!(error.contains("returned no Recycle Bin item"), "{error}");
    assert!(!file.exists());
}

/// One value in drive C:'s Recycle Bin settings, the ones behind
/// "Recycle Bin Properties". Put back to `after` when dropped.
struct BinSetting {
    key: String,
    name: &'static str,
    after: &'static str,
}

impl BinSetting {
    fn new(name: &'static str, during: &str, after: &'static str) -> Self {
        let output = Command::new("mountvol").args(["C:", "/L"]).output().unwrap();
        let volume = String::from_utf8(output.stdout).unwrap();
        let guid = &volume[volume.find('{').unwrap()..=volume.find('}').unwrap()];
        let key = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}");
        run("reg", &["add", &key, "/v", name, "/t", "REG_DWORD", "/d", during, "/f"]);
        BinSetting { key, name, after }
    }
}

impl Drop for BinSetting {
    fn drop(&mut self) {
        run("reg", &["add", &self.key, "/v", self.name, "/t", "REG_DWORD", "/d", self.after, "/f"]);
    }
}

#[test]
fn disabled_recycle_bin_is_refused_and_the_file_stays() {
    let dir = fresh("disabled");
    let file = dir.join("keep.txt");
    fs::write(&file, "data").unwrap();
    let _setting = BinSetting::new("NukeOnDelete", "1", "0");
    let error = message(trash(&file));
    assert!(error.contains("would delete this permanently"), "{error}");
    assert_eq!(read(&file), "data");
    assert_eq!(names(&dir), ["keep.txt"]);
}

/// The nuke warning does not cover this case either.
#[test]
fn control_without_the_guards_a_disabled_bin_deletes_permanently() {
    let file = fresh("disabled-control").join("gone.txt");
    fs::write(&file, "data").unwrap();
    let _setting = BinSetting::new("NukeOnDelete", "1", "0");
    let error = message(trash_unguarded(&file, true));
    assert!(error.contains("returned no Recycle Bin item"), "{error}");
    assert!(!file.exists());
}

const FIVE_MB: usize = 5 << 20;

/// Windows' prompts during one test. `run-in-sandbox.ps1` starts a helper that
/// logs each prompt to `dialogs.txt` and answers it with the key in `answer.txt`.
struct Prompts {
    seen_before: usize,
}

impl Prompts {
    const LOG: &str = r"C:\s4-out\dialogs.txt";
    const ANSWER: &str = r"C:\s4-out\answer.txt";

    fn answer(key: &str) -> Self {
        fs::write(Self::ANSWER, key).unwrap();
        Prompts { seen_before: fs::read_to_string(Self::LOG).unwrap_or_default().len() }
    }

    /// Only the prompts shown since this test started.
    fn shown(&self) -> String {
        fs::read_to_string(Self::LOG).unwrap_or_default()[self.seen_before..].to_string()
    }
}

impl Drop for Prompts {
    fn drop(&mut self) {
        let _ = fs::remove_file(Self::ANSWER);
    }
}

#[test]
fn file_over_the_bin_size_limit_makes_windows_ask_and_no_keeps_it() {
    let dir = fresh("too-big");
    let file = dir.join("video.bin");
    fs::write(&file, vec![7u8; FIVE_MB]).unwrap();
    let before = fs::metadata(&file).unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("n");
    let error = message(trash(&file));
    assert!(error.contains("0x80270000"), "{error}"); // cancelled by the user
    assert!(prompts.shown().contains("This file is too big to recycle"));
    assert_eq!(fs::read(&file).unwrap(), vec![7u8; FIVE_MB]);
    let after = fs::metadata(&file).unwrap();
    assert_eq!(after.created().unwrap(), before.created().unwrap());
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
    assert_eq!(names(&dir), ["video.bin"]);
}

#[test]
fn file_over_the_bin_size_limit_and_yes_deletes_it_permanently() {
    let dir = fresh("too-big-yes");
    let file = dir.join("video.bin");
    fs::write(&file, vec![7u8; FIVE_MB]).unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("y");
    let error = message(trash(&file));
    assert!(prompts.shown().contains("This file is too big to recycle"));
    assert!(error.contains("returned no Recycle Bin item"), "{error}");
    assert!(!file.exists());
}

/// The root cause: FOF_NO_UI answers Yes to the "too big" prompt.
#[test]
fn control_without_the_warning_a_file_over_the_limit_is_deleted_permanently() {
    let file = fresh("too-big-control").join("video.bin");
    fs::write(&file, vec![7u8; FIVE_MB]).unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("n");
    let error = message(trash_unguarded(&file, false));
    assert!(error.contains("returned no Recycle Bin item"), "{error}");
    assert!(!file.exists());
    assert_eq!(prompts.shown(), "");
}

/// Windows asks before guard 2 is consulted. The small folder shows it is the size.
#[test]
fn folder_over_the_bin_size_limit_makes_windows_ask_and_a_small_one_does_not() {
    let root = fresh("too-big-folder");
    let (big, small) = (root.join("videos"), root.join("notes"));
    fs::create_dir(&big).unwrap();
    fs::write(big.join("video.bin"), vec![7u8; FIVE_MB]).unwrap();
    fs::create_dir(&small).unwrap();
    fs::write(small.join("note.txt"), "data").unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("n");
    let error = message(trash(&big));
    assert!(error.contains("0x80270000"), "{error}"); // cancelled by the user
    assert!(prompts.shown().contains("This folder is too big to recycle"));
    assert_eq!(fs::read(big.join("video.bin")).unwrap().len(), FIVE_MB);
    let item = trash(&small).unwrap();
    assert_eq!(read(&item.recycled.join("note.txt")), "data");
}

#[test]
fn folder_over_the_bin_size_limit_and_yes_is_then_refused_by_guard_2() {
    let dir = fresh("too-big-folder-yes").join("videos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("video.bin"), vec![7u8; FIVE_MB]).unwrap();
    fs::write(dir.join("note.txt"), "data").unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("y");
    let error = message(trash(&dir));
    assert!(prompts.shown().contains("This folder is too big to recycle"));
    // Windows offers a file inside the folder, not the folder itself.
    let offered_a_file = ["note.txt", "video.bin"]
        .iter()
        .any(|name| error.contains(&format!("permanently: {:?}", Some(dir.join(name)))));
    assert!(offered_a_file, "{error}");
    assert_eq!(fs::read(dir.join("video.bin")).unwrap().len(), FIVE_MB);
    assert_eq!(read(&dir.join("note.txt")), "data");
}

#[test]
fn control_without_the_guards_or_warning_a_folder_over_the_limit_is_deleted_permanently() {
    let dir = fresh("too-big-folder-control").join("videos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("video.bin"), vec![7u8; FIVE_MB]).unwrap();
    let _setting = BinSetting::new("MaxCapacity", "1", "10000");
    let prompts = Prompts::answer("n");
    let error = message(trash_unguarded(&dir, false));
    assert!(error.contains("returned no Recycle Bin item"), "{error}");
    assert!(!dir.exists());
    assert_eq!(prompts.shown(), "");
}