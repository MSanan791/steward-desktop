//! How awkward Windows paths behave, with ordinary paths and with `\\?\`
//! (verbatim) paths. Every test works in its own new folder under Cargo's
//! target directory.

use s3_no_replace_move::move_no_replace;
use std::fs;
use std::path::{Path, PathBuf};

const ERROR_PATH_NOT_FOUND: i32 = 3;
const ERROR_ALREADY_EXISTS: i32 = 183;

struct Dir {
    plain: PathBuf,
    verbatim: PathBuf,
}

impl Dir {
    fn new(name: &str) -> Self {
        let plain = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&plain);
        fs::create_dir(&plain).unwrap();
        // On Windows, canonicalize returns the `\\?\` form.
        let verbatim = fs::canonicalize(&plain).unwrap();
        Dir { plain, verbatim }
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.verbatim)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn deep(root: &Path) -> PathBuf {
    let mut path = root.to_path_buf();
    for _ in 0..6 {
        path.push("x".repeat(50));
    }
    assert!(path.as_os_str().len() > 300);
    path
}

// Paths over 260 characters.

#[test]
fn long_path_works_through_std() {
    let d = Dir::new("long_std");
    let dir = deep(&d.plain);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a"), "data").unwrap();
    assert_eq!(read(&dir.join("a")), "data");
}

#[test]
fn long_path_fails_in_a_raw_call_with_a_plain_path() {
    let d = Dir::new("long_plain");
    let dir = deep(&d.plain);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a"), "data").unwrap();
    let error = move_no_replace(&dir.join("a"), &dir.join("b")).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_PATH_NOT_FOUND));
    assert_eq!(read(&dir.join("a")), "data");
}

#[test]
fn long_path_works_in_a_raw_call_with_a_verbatim_path() {
    let d = Dir::new("long_verbatim");
    let dir = deep(&d.verbatim);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a"), "data").unwrap();
    move_no_replace(&dir.join("a"), &dir.join("b")).unwrap();
    assert_eq!(read(&dir.join("b")), "data");
}

// Trailing dots and spaces.

#[test]
fn plain_write_to_trailing_dot_overwrites_the_neighbour() {
    let d = Dir::new("dot_write");
    fs::write(d.plain.join("a"), "neighbour").unwrap();
    fs::write(d.plain.join("a."), "new").unwrap();
    assert_eq!(d.names(), ["a"]);
    assert_eq!(read(&d.plain.join("a")), "new");
}

#[test]
fn plain_write_to_trailing_space_overwrites_the_neighbour() {
    let d = Dir::new("space_write");
    fs::write(d.plain.join("a"), "neighbour").unwrap();
    fs::write(d.plain.join("a "), "new").unwrap();
    assert_eq!(d.names(), ["a"]);
    assert_eq!(read(&d.plain.join("a")), "new");
}

#[test]
fn plain_delete_of_trailing_dot_deletes_the_neighbour() {
    let d = Dir::new("dot_delete");
    fs::write(d.verbatim.join("a"), "neighbour").unwrap();
    fs::write(d.verbatim.join("a."), "the one to delete").unwrap();
    fs::remove_file(d.plain.join("a.")).unwrap();
    assert_eq!(d.names(), ["a."]);
}

#[test]
fn verbatim_paths_touch_only_the_named_file() {
    let d = Dir::new("dot_verbatim");
    fs::write(d.verbatim.join("a"), "neighbour").unwrap();
    for name in ["a.", "a "] {
        let path = d.verbatim.join(name);
        fs::write(&path, "odd").unwrap();
        assert_eq!(read(&path), "odd");
        move_no_replace(&path, &d.verbatim.join("moved")).unwrap();
        fs::remove_file(d.verbatim.join("moved")).unwrap();
        fs::write(&path, "odd").unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(d.names(), ["a"]);
        assert_eq!(read(&d.verbatim.join("a")), "neighbour");
    }
}

// Reserved device names.

#[test]
fn plain_copy_to_nul_reports_success_and_copies_nothing() {
    let d = Dir::new("nul_copy");
    fs::write(d.plain.join("source"), "data").unwrap();
    assert_eq!(fs::copy(d.plain.join("source"), d.plain.join("NUL")).unwrap(), 4);
    assert_eq!(d.names(), ["source"]);
}

#[test]
fn plain_write_to_nul_is_discarded_in_any_case() {
    let d = Dir::new("nul_write");
    for name in ["NUL", "nul"] {
        fs::write(d.plain.join(name), "data").unwrap();
    }
    assert!(d.names().is_empty());
}

#[test]
fn verbatim_copy_to_nul_makes_a_real_file() {
    let d = Dir::new("nul_verbatim");
    fs::write(d.verbatim.join("source"), "data").unwrap();
    fs::copy(d.verbatim.join("source"), d.verbatim.join("NUL")).unwrap();
    assert_eq!(d.names(), ["NUL", "source"]);
    assert_eq!(read(&d.verbatim.join("NUL")), "data");
}

#[test]
fn nul_with_an_extension_is_an_ordinary_file_on_this_build() {
    let d = Dir::new("nul_ext");
    for name in ["NUL.tar.gz", "NUL.txt"] {
        fs::write(d.plain.join(name), "data").unwrap();
    }
    assert_eq!(d.names(), ["NUL.tar.gz", "NUL.txt"]);
}

/// Resolved without opening anything, so no console or port is touched.
#[test]
fn how_reserved_names_resolve_inside_a_folder_on_this_build() {
    let d = Dir::new("reserved");
    for name in ["CON", "CON.txt", "PRN", "AUX", "COM1", "COM1.txt", "LPT1"] {
        let plain = d.plain.join(name);
        assert_eq!(std::path::absolute(&plain).unwrap(), plain, "{name}");
    }
    assert_eq!(std::path::absolute(d.plain.join("NUL")).unwrap(), Path::new(r"\\.\NUL"));
}

// Network paths, through this machine's own administrative share.

fn unc_move(test: &str, root: &str) {
    let d = Dir::new(test);
    let rest = d.plain.to_str().unwrap().strip_prefix(r"C:\").expect("run from drive C:");
    let base = PathBuf::from(format!(r"{root}\{rest}"));
    fs::write(base.join("source"), "source").unwrap();
    fs::write(base.join("taken"), "taken").unwrap();
    let error = move_no_replace(&base.join("source"), &base.join("taken")).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_ALREADY_EXISTS));
    assert_eq!(read(&d.plain.join("taken")), "taken");
    move_no_replace(&base.join("source"), &base.join("free")).unwrap();
    assert_eq!(d.names(), ["free", "taken"]);
}

#[test]
fn unc_path_moves_and_refuses_to_overwrite() {
    unc_move("unc_plain", r"\\localhost\C$");
}

#[test]
fn verbatim_unc_path_moves_and_refuses_to_overwrite() {
    unc_move("unc_verbatim", r"\\?\UNC\localhost\C$");
}

// Case-only renames. Files are covered by S3.

#[test]
fn folder_case_only_rename_works() {
    let d = Dir::new("folder_case");
    fs::create_dir(d.plain.join("photos")).unwrap();
    fs::write(d.plain.join("photos").join("inside"), "data").unwrap();
    move_no_replace(&d.plain.join("photos"), &d.plain.join("Photos")).unwrap();
    assert_eq!(d.names(), ["Photos"]);
    assert_eq!(read(&d.plain.join("Photos").join("inside")), "data");
}
