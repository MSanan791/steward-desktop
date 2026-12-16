//! Every test works in its own new folder under Cargo's target directory.

use s3_no_replace_move::move_no_replace;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Barrier};

const ERROR_ALREADY_EXISTS: i32 = 183;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Dir(path)
    }
    fn file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
    /// A folder holding one file, `inside`, with the given content.
    fn folder(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), content).unwrap();
        path
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn assert_refused(from: &Path, to: &Path) {
    let error = move_no_replace(from, to).expect_err("the move must be refused");
    assert_eq!(error.raw_os_error(), Some(ERROR_ALREADY_EXISTS), "{error}");
}

fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap()
        .status;
    assert!(status.success());
}

#[test]
fn file_to_free_name_moves() {
    let d = Dir::new("file_free");
    let (from, to) = (d.file("a", "source"), d.0.join("b"));
    move_no_replace(&from, &to).unwrap();
    assert!(!from.exists());
    assert_eq!(read(&to), "source");
}

#[test]
fn folder_to_free_name_moves() {
    let d = Dir::new("folder_free");
    let (from, to) = (d.folder("a", "source"), d.0.join("b"));
    move_no_replace(&from, &to).unwrap();
    assert!(!from.exists());
    assert_eq!(read(&to.join("inside")), "source");
}

#[test]
fn file_onto_file() {
    let d = Dir::new("file_file");
    let (from, to) = (d.file("a", "source"), d.file("b", "target"));
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert_eq!(read(&to), "target");
}

#[test]
fn file_onto_read_only_file() {
    let d = Dir::new("file_readonly");
    let (from, to) = (d.file("a", "source"), d.file("b", "target"));
    let mut permissions = fs::metadata(&to).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&to, permissions.clone()).unwrap();
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert_eq!(read(&to), "target");
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&to, permissions).unwrap();
}

#[test]
fn file_onto_name_differing_only_in_case() {
    let d = Dir::new("file_case");
    let (from, existing) = (d.file("a", "source"), d.file("Report.txt", "target"));
    assert_refused(&from, &d.0.join("REPORT.TXT"));
    assert_eq!(read(&from), "source");
    assert_eq!(read(&existing), "target");
}

#[test]
fn file_onto_empty_folder() {
    let d = Dir::new("file_emptydir");
    let (from, to) = (d.file("a", "source"), d.0.join("b"));
    fs::create_dir(&to).unwrap();
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}

#[test]
fn file_onto_full_folder() {
    let d = Dir::new("file_fulldir");
    let (from, to) = (d.file("a", "source"), d.folder("b", "target"));
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert_eq!(read(&to.join("inside")), "target");
}

#[test]
fn folder_onto_empty_folder() {
    let d = Dir::new("folder_emptydir");
    let (from, to) = (d.folder("a", "source"), d.0.join("b"));
    fs::create_dir(&to).unwrap();
    assert_refused(&from, &to);
    assert_eq!(read(&from.join("inside")), "source");
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}

#[test]
fn folder_onto_full_folder() {
    let d = Dir::new("folder_fulldir");
    let (from, to) = (d.folder("a", "source"), d.folder("b", "target"));
    assert_refused(&from, &to);
    assert_eq!(read(&from.join("inside")), "source");
    assert_eq!(read(&to.join("inside")), "target");
}

#[test]
fn folder_onto_file() {
    let d = Dir::new("folder_file");
    let (from, to) = (d.folder("a", "source"), d.file("b", "target"));
    assert_refused(&from, &to);
    assert_eq!(read(&from.join("inside")), "source");
    assert_eq!(read(&to), "target");
}

#[test]
fn file_onto_junction() {
    let d = Dir::new("file_junction");
    let (from, real) = (d.file("a", "source"), d.folder("real", "target"));
    let to = d.0.join("link");
    junction(&to, &real);
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert_eq!(read(&to.join("inside")), "target");
    fs::remove_dir(&to).unwrap();
}

#[test]
fn file_onto_dangling_junction() {
    let d = Dir::new("file_dangling");
    let (from, real) = (d.file("a", "source"), d.folder("real", "target"));
    let to = d.0.join("link");
    junction(&to, &real);
    fs::remove_dir_all(&real).unwrap();
    assert!(!to.exists(), "exists() follows the link and reports the name as free");
    assert_refused(&from, &to);
    assert_eq!(read(&from), "source");
    assert!(fs::symlink_metadata(&to).is_ok());
    fs::remove_dir(&to).unwrap();
}

/// The reason the engine cannot use the standard library here.
#[test]
fn control_std_rename_overwrites() {
    let d = Dir::new("control_std");
    let (from, to) = (d.file("a", "source"), d.file("b", "target"));
    fs::rename(&from, &to).unwrap();
    assert_eq!(read(&to), "source");
}

#[test]
fn case_only_rename_of_the_same_file_works() {
    let d = Dir::new("case_self");
    let from = d.file("report.txt", "source");
    move_no_replace(&from, &d.0.join("Report.txt")).unwrap();
    let names: Vec<_> = fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["Report.txt"]);
}

/// The exception: when the existing name is a hard link to the source, the call
/// succeeds and removes the source name. The engine must check for this itself,
/// or Undo would take away a name that existed before the move.
#[test]
fn file_onto_its_own_hard_link_succeeds_and_drops_the_source_name() {
    let d = Dir::new("hardlink");
    let from = d.file("a", "source");
    let to = d.0.join("b");
    fs::hard_link(&from, &to).unwrap();
    move_no_replace(&from, &to).unwrap();
    let names: Vec<_> = fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["b"]);
    assert_eq!(read(&to), "source");
}

/// Many movers, one free name, released at the same instant. If the existence
/// check and the rename were separate steps, some round would have two winners.
#[test]
fn race_has_exactly_one_winner() {
    const MOVERS: usize = 8;
    const ROUNDS: usize = 5_000;
    let d = Dir::new("race");
    let to = d.0.join("target");
    for round in 0..ROUNDS {
        let sources: Vec<PathBuf> = (0..MOVERS)
            .map(|i| d.file(&format!("s{i}"), &i.to_string()))
            .collect();
        let gate = Arc::new(Barrier::new(MOVERS));
        let threads: Vec<_> = sources
            .iter()
            .cloned()
            .map(|from| {
                let (gate, to) = (gate.clone(), to.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    move_no_replace(&from, &to)
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let winners: Vec<usize> = (0..MOVERS).filter(|&i| results[i].is_ok()).collect();
        assert_eq!(winners.len(), 1, "round {round}: {results:?}");
        assert_eq!(read(&to), winners[0].to_string(), "round {round}");
        for (i, result) in results.iter().enumerate() {
            if let Err(error) = result {
                assert_eq!(error.raw_os_error(), Some(ERROR_ALREADY_EXISTS), "round {round}: {error}");
                assert_eq!(read(&sources[i]), i.to_string(), "round {round}");
                fs::remove_file(&sources[i]).unwrap();
            }
        }
        fs::remove_file(&to).unwrap();
    }
}
