//! M0 S5: what `notify` 9.0.0 reports on Windows (ReadDirectoryChangesW).
//! Every test works in its own folder under Cargo's target directory, and
//! uses the configuration M1 ships (extended information on) unless it says otherwise.

use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);
const BURST: usize = 10_000;

/// What M1 ships: Windows reports each item's kind with the change.
fn extended() -> Config {
    Config::default().with_windows_extended_information(true)
}

fn fresh(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("s5").join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct Watch {
    _watcher: RecommendedWatcher,
    rx: Receiver<notify::Result<Event>>,
    seen: Vec<Event>,
    errors: Vec<String>,
    /// Files reported as created, kept as events arrive so checks stay cheap.
    created: HashSet<PathBuf>,
}

impl Watch {
    fn new(dir: &Path) -> Self {
        Self::held(dir, extended()).0
    }

    /// A watch whose handler stops at its first event until the returned
    /// sender is used or dropped, so Windows' queue fills up meanwhile.
    fn held(dir: &Path, config: Config) -> (Self, Sender<()>) {
        let (release, wait) = channel::<()>();
        let (tx, rx) = channel();
        let mut first = Some(wait);
        let handler = move |event| {
            if let Some(wait) = first.take() {
                let _ = wait.recv();
            }
            let _ = tx.send(event);
        };
        let mut watcher = RecommendedWatcher::new(handler, config).unwrap();
        watcher.watch(dir, RecursiveMode::Recursive).unwrap();
        let watch = Watch { _watcher: watcher, rx, seen: Vec::new(), errors: Vec::new(), created: HashSet::new() };
        (watch, release)
    }

    fn renames(&self) -> usize {
        self.seen.iter().filter(|e| e.kind == FROM || e.kind == TO).count()
    }

    /// Collects events until `done` holds, or fails after `WAIT`.
    fn until(&mut self, done: impl Fn(&Watch) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(self) {
            match self.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Ok(event)) => {
                    if event.kind == EventKind::Create(CreateKind::File) {
                        self.created.extend(event.paths.iter().cloned());
                    }
                    self.seen.push(event)
                }
                Ok(Err(error)) => self.errors.push(format!("{error:?}")),
                Err(_) => panic!("timed out; events {:#?}; errors {:#?}", self.seen, self.errors),
            }
        }
    }

    fn position(&self, kind: EventKind, path: &Path) -> Option<usize> {
        self.seen.iter().position(|e| e.kind == kind && e.paths.iter().any(|p| p == path))
    }

    fn saw(&self, kind: EventKind, path: &Path) -> bool {
        self.position(kind, path).is_some()
    }

    fn rescan(&self) -> bool {
        self.seen.iter().any(Event::need_rescan)
    }
}

const FROM: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::From));
const TO: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::To));

#[test]
fn create_modify_and_delete_a_file() {
    let dir = fresh("basic");
    let old = dir.join("old.txt");
    fs::write(&old, "1").unwrap();
    let mut watch = Watch::new(&dir);

    let new = dir.join("new.txt");
    fs::write(&new, "1").unwrap();
    watch.until(|w| w.saw(EventKind::Create(CreateKind::File), &new));

    fs::OpenOptions::new().append(true).open(&old).unwrap().write_all(b"2").unwrap();
    watch.until(|w| w.saw(EventKind::Modify(ModifyKind::Any), &old));

    fs::remove_file(&old).unwrap();
    watch.until(|w| w.saw(EventKind::Remove(RemoveKind::File), &old));
}

#[test]
fn file_rename_reports_old_then_new_name_next_to_each_other() {
    let dir = fresh("rename-file");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    fs::write(&a, "data").unwrap();
    let mut watch = Watch::new(&dir);
    fs::rename(&a, &b).unwrap();
    watch.until(|w| w.saw(FROM, &a) && w.saw(TO, &b));
    assert_eq!(watch.position(TO, &b), watch.position(FROM, &a).map(|i| i + 1));
}

#[test]
fn folder_rename_inside_the_watch_reports_old_then_new_name() {
    let dir = fresh("rename-folder");
    let (a, b) = (dir.join("photos"), dir.join("pictures"));
    fs::create_dir(&a).unwrap();
    fs::write(a.join("x.jpg"), "data").unwrap();
    let mut watch = Watch::new(&dir);
    fs::rename(&a, &b).unwrap();
    watch.until(|w| w.saw(FROM, &a) && w.saw(TO, &b));
    assert_eq!(watch.position(TO, &b), watch.position(FROM, &a).map(|i| i + 1));
}

#[test]
fn files_in_a_new_subfolder_are_reported() {
    let dir = fresh("subfolder");
    let mut watch = Watch::new(&dir);
    let sub = dir.join("new folder");
    fs::create_dir(&sub).unwrap();
    let file = sub.join("x.txt");
    fs::write(&file, "data").unwrap();
    watch.until(|w| {
        w.saw(EventKind::Create(CreateKind::Folder), &sub) && w.saw(EventKind::Create(CreateKind::File), &file)
    });
}

fn burst(dir: &Path) -> HashSet<PathBuf> {
    (0..BURST)
        .map(|i| {
            let path = dir.join(format!("{i:05}.txt"));
            fs::write(&path, "x").unwrap();
            path
        })
        .collect()
}

/// The pass bar: either every file is reported, or the loss is flagged.
#[test]
fn burst_of_10000_files_is_reported_in_full_or_flagged_for_rescan() {
    let dir = fresh("burst");
    let mut watch = Watch::new(&dir);
    let expected = burst(&dir);
    watch.until(|w| w.rescan() || w.created == expected);
    println!("burst: rescan = {}, files reported = {}", watch.rescan(), watch.created.len());
}

/// A consumer that falls behind overflows Windows' buffer; notify must say so.
#[test]
fn a_stalled_consumer_gets_a_rescan_event() {
    let dir = fresh("stalled");
    let (mut watch, release) = Watch::held(&dir, extended());
    let expected = burst(&dir);
    drop(release);
    watch.until(Watch::rescan);
    println!("stalled: files reported before the rescan = {}", watch.created.len());
    assert!(watch.created.len() < expected.len());
}

/// notify documents this: a renamed watch root keeps reporting its old paths.
/// The rename itself is not reported.
#[test]
fn renamed_watch_root_is_not_reported_and_reports_the_old_path() {
    let parent = fresh("root-rename");
    let root = parent.join("watched");
    fs::create_dir(&root).unwrap();
    let mut watch = Watch::new(&root);
    let moved = parent.join("moved");
    fs::rename(&root, &moved).unwrap();
    fs::write(moved.join("x.txt"), "data").unwrap();
    watch.until(|w| w.saw(EventKind::Create(CreateKind::File), &root.join("x.txt")));
    assert!(!root.exists());
    let under_old_root = |p: &PathBuf| p.starts_with(&root) && p != &root;
    assert!(watch.seen.iter().all(|e| e.paths.iter().all(under_old_root)), "{:?}", watch.seen);
}

#[test]
fn deleted_watch_root_is_reported() {
    let parent = fresh("root-delete");
    let root = parent.join("watched");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("x.txt"), "data").unwrap();
    let mut watch = Watch::new(&root);
    fs::remove_dir_all(&root).unwrap();
    watch.until(|w| w.saw(EventKind::Remove(RemoveKind::Folder), &root));
    let contents = watch.position(EventKind::Remove(RemoveKind::File), &root.join("x.txt"));
    assert!(contents < watch.position(EventKind::Remove(RemoveKind::Folder), &root), "{:?}", watch.seen);
    assert!(contents.is_some());
    assert_eq!(watch.errors, Vec::<String>::new());
}

/// Only a rename within one folder is a rename pair. A move between folders,
/// into or out of the watch, is a plain remove and create.
#[test]
fn moves_between_folders_are_remove_and_create() {
    let parent = fresh("moves");
    let root = parent.join("watched");
    let (s1, s2) = (root.join("s1"), root.join("s2"));
    fs::create_dir_all(&s1).unwrap();
    fs::create_dir_all(&s2).unwrap();
    fs::write(s1.join("a.txt"), "a").unwrap();
    fs::write(root.join("out.txt"), "out").unwrap();
    fs::write(parent.join("in.txt"), "in").unwrap();
    let mut watch = Watch::new(&root);

    fs::rename(s1.join("a.txt"), s2.join("a.txt")).unwrap();
    fs::rename(root.join("out.txt"), parent.join("out.txt")).unwrap();
    fs::rename(parent.join("in.txt"), root.join("in.txt")).unwrap();
    watch.until(|w| {
        w.saw(EventKind::Remove(RemoveKind::File), &s1.join("a.txt"))
            && w.saw(EventKind::Create(CreateKind::File), &s2.join("a.txt"))
            && w.saw(EventKind::Remove(RemoveKind::File), &root.join("out.txt"))
            && w.saw(EventKind::Create(CreateKind::File), &root.join("in.txt"))
    });
    assert_eq!(watch.renames(), 0, "{:?}", watch.seen);
}

/// The control for M1's configuration: the kind of a new item.
/// Without extended information notify asks the disk
/// when it delivers the event, so an item replaced in the meantime is misreported.
fn kind_of_a_replaced_item(name: &str, extended: bool) -> EventKind {
    let dir = fresh(name);
    let config = if extended { self::extended() } else { Config::default() };
    let (mut watch, release) = Watch::held(&dir, config);
    fs::write(dir.join("trigger.txt"), "t").unwrap(); // its event holds the handler
    let x = dir.join("x");
    fs::write(&x, "file").unwrap();
    fs::remove_file(&x).unwrap();
    fs::create_dir(&x).unwrap();
    drop(release);
    watch.until(|w| w.seen.iter().filter(|e| e.kind.is_create() && e.paths.contains(&x)).count() == 2);
    watch.seen.iter().find(|e| e.kind.is_create() && e.paths.contains(&x)).unwrap().kind
}

#[test]
fn without_extended_information_a_replaced_file_is_reported_as_a_folder() {
    assert_eq!(kind_of_a_replaced_item("kind-default", false), EventKind::Create(CreateKind::Folder));
}

#[test]
fn with_extended_information_kinds_are_exact() {
    assert_eq!(kind_of_a_replaced_item("kind-extended", true), EventKind::Create(CreateKind::File));

    let dir = fresh("kind-extended-remove");
    let (file, folder) = (dir.join("f.txt"), dir.join("d"));
    fs::write(&file, "f").unwrap();
    fs::create_dir(&folder).unwrap();
    let (mut watch, release) = Watch::held(&dir, extended());
    drop(release);
    fs::remove_file(&file).unwrap();
    fs::remove_dir(&folder).unwrap();
    watch.until(|w| {
        w.saw(EventKind::Remove(RemoveKind::File), &file) && w.saw(EventKind::Remove(RemoveKind::Folder), &folder)
    });
}
