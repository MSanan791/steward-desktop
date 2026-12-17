//! Delete to the Recycle Bin with `IFileOperation`, capturing the exact item
//! Windows creates, and restore that item without replacing anything.
//! COM is declared by hand; the spike has no external dependencies.

use s3_no_replace_move::move_no_replace;
use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, ptr};

type Hr = i32;
type Obj = *mut c_void;
const S_OK: Hr = 0;
const E_ABORT: Hr = 0x8000_4004_u32 as Hr;
const E_NOINTERFACE: Hr = 0x8000_4002_u32 as Hr;

#[repr(C)]
#[derive(PartialEq)]
struct Guid(u32, u16, u16, [u8; 8]);

const CLSID_FILE_OPERATION: Guid = Guid(0x3ad05575, 0x8857, 0x4850, [0x92, 0x77, 0x11, 0xb8, 0x5b, 0xdb, 0x8e, 0x09]);
const IID_FILE_OPERATION: Guid = Guid(0x947aab5f, 0x0a5c, 0x4c13, [0xb4, 0xd6, 0x4b, 0xf7, 0x83, 0x6f, 0xc9, 0xf8]);
const IID_SHELL_ITEM: Guid = Guid(0x43826d1e, 0xe718, 0x42ee, [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe]);
const IID_SINK: Guid = Guid(0x04b0f1a7, 0x9490, 0x44bc, [0x96, 0xe1, 0x42, 0x96, 0xa3, 0x12, 0x52, 0xe2]);
const IID_UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

const FOF_NO_UI: u32 = 0x0614;
const FOFX_EARLYFAILURE: u32 = 0x0010_0000;
const FOFX_RECYCLEONDELETE: u32 = 0x0008_0000;
const TSF_DELETE_RECYCLE_IF_POSSIBLE: u32 = 0x80;
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> Hr;
    fn CoUninitialize();
    fn CoCreateInstance(clsid: *const Guid, outer: Obj, context: u32, iid: *const Guid, out: *mut Obj) -> Hr;
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(path: *const u16, ctx: Obj, iid: *const Guid, out: *mut Obj) -> Hr;
}

/// Function pointer number `index` in a COM object's vtable.
unsafe fn method(object: Obj, index: usize) -> *const c_void {
    unsafe { *(*(object as *const *const *const c_void)).add(index) }
}

unsafe fn release(object: Obj) {
    let f: unsafe extern "system" fn(Obj) -> u32 = unsafe { std::mem::transmute(method(object, 2)) };
    unsafe { f(object) };
}

unsafe fn file_system_path(item: Obj) -> Option<PathBuf> {
    if item.is_null() {
        return None;
    }
    let f: unsafe extern "system" fn(Obj, u32, *mut *mut u16) -> Hr =
        unsafe { std::mem::transmute(method(item, 5)) };
    let mut raw: *mut u16 = ptr::null_mut();
    if unsafe { f(item, SIGDN_FILESYSPATH, &mut raw) } < 0 {
        return None;
    }
    let mut len = 0;
    while unsafe { *raw.add(len) } != 0 {
        len += 1;
    }
    let path = PathBuf::from(OsString::from_wide(unsafe { std::slice::from_raw_parts(raw, len) }));
    unsafe { CoTaskMemFree(raw.cast()) };
    Some(path)
}

#[repr(C)]
struct Sink {
    vtable: *const SinkVtable,
    /// The path the caller asked to delete. Anything else is vetoed.
    expected: PathBuf,
    guard: bool,
    offered: Option<PathBuf>,
    veto: Option<String>,
    result: Option<Hr>,
    recycled: Option<PathBuf>,
}

#[repr(C)]
struct SinkVtable {
    query: unsafe extern "system" fn(*mut Sink, *const Guid, *mut Obj) -> Hr,
    add_ref: unsafe extern "system" fn(*mut Sink) -> u32,
    release: unsafe extern "system" fn(*mut Sink) -> u32,
    start: unsafe extern "system" fn(*mut Sink) -> Hr,
    finish: unsafe extern "system" fn(*mut Sink, Hr) -> Hr,
    pre_rename: unsafe extern "system" fn(*mut Sink, u32, Obj, *const u16) -> Hr,
    post_rename: unsafe extern "system" fn(*mut Sink, u32, Obj, *const u16, Hr, Obj) -> Hr,
    pre_move: unsafe extern "system" fn(*mut Sink, u32, Obj, Obj, *const u16) -> Hr,
    post_move: unsafe extern "system" fn(*mut Sink, u32, Obj, Obj, *const u16, Hr, Obj) -> Hr,
    pre_copy: unsafe extern "system" fn(*mut Sink, u32, Obj, Obj, *const u16) -> Hr,
    post_copy: unsafe extern "system" fn(*mut Sink, u32, Obj, Obj, *const u16, Hr, Obj) -> Hr,
    pre_delete: unsafe extern "system" fn(*mut Sink, u32, Obj) -> Hr,
    post_delete: unsafe extern "system" fn(*mut Sink, u32, Obj, Hr, Obj) -> Hr,
    pre_new: unsafe extern "system" fn(*mut Sink, u32, Obj, *const u16) -> Hr,
    post_new: unsafe extern "system" fn(*mut Sink, u32, Obj, *const u16, *const u16, u32, Hr, Obj) -> Hr,
    progress: unsafe extern "system" fn(*mut Sink, u32, u32) -> Hr,
    reset_timer: unsafe extern "system" fn(*mut Sink) -> Hr,
    pause_timer: unsafe extern "system" fn(*mut Sink) -> Hr,
    resume_timer: unsafe extern "system" fn(*mut Sink) -> Hr,
}

unsafe extern "system" fn query(this: *mut Sink, iid: *const Guid, out: *mut Obj) -> Hr {
    unsafe {
        if *iid == IID_UNKNOWN || *iid == IID_SINK {
            *out = this.cast();
            S_OK
        } else {
            *out = ptr::null_mut();
            E_NOINTERFACE
        }
    }
}
// The sink lives on the caller's stack and outlives the operation.
unsafe extern "system" fn one(_: *mut Sink) -> u32 { 1 }
unsafe extern "system" fn ok0(_: *mut Sink) -> Hr { S_OK }
unsafe extern "system" fn ok_finish(_: *mut Sink, _: Hr) -> Hr { S_OK }
unsafe extern "system" fn no_rename(_: *mut Sink, _: u32, _: Obj, _: *const u16) -> Hr { E_ABORT }
unsafe extern "system" fn ok_rename(_: *mut Sink, _: u32, _: Obj, _: *const u16, _: Hr, _: Obj) -> Hr { S_OK }
unsafe extern "system" fn no_transfer(_: *mut Sink, _: u32, _: Obj, _: Obj, _: *const u16) -> Hr { E_ABORT }
unsafe extern "system" fn ok_transfer(_: *mut Sink, _: u32, _: Obj, _: Obj, _: *const u16, _: Hr, _: Obj) -> Hr { S_OK }
unsafe extern "system" fn no_new(_: *mut Sink, _: u32, _: Obj, _: *const u16) -> Hr { E_ABORT }
unsafe extern "system" fn ok_new(_: *mut Sink, _: u32, _: Obj, _: *const u16, _: *const u16, _: u32, _: Hr, _: Obj) -> Hr { S_OK }
unsafe extern "system" fn ok_progress(_: *mut Sink, _: u32, _: u32) -> Hr { S_OK }

/// Last chance to stop: refuse if Windows is about to delete permanently, or
/// about to delete something other than the path we were given.
unsafe extern "system" fn pre_delete(this: *mut Sink, flags: u32, item: Obj) -> Hr {
    let sink = unsafe { &mut *this };
    sink.offered = unsafe { file_system_path(item) };
    if !sink.guard {
        return S_OK;
    }
    if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE == 0 {
        sink.veto = Some("Windows would delete this permanently".into());
    } else if sink.offered.as_deref().map(Path::as_os_str) != Some(sink.expected.as_os_str()) {
        sink.veto = Some(format!("Windows resolved the path to {:?}", sink.offered));
    }
    if sink.veto.is_some() { E_ABORT } else { S_OK }
}

unsafe extern "system" fn post_delete(this: *mut Sink, _: u32, _: Obj, result: Hr, created: Obj) -> Hr {
    let sink = unsafe { &mut *this };
    sink.result = Some(result);
    sink.recycled = unsafe { file_system_path(created) };
    S_OK
}

static VTABLE: SinkVtable = SinkVtable {
    query,
    add_ref: one,
    release: one,
    start: ok0,
    finish: ok_finish,
    pre_rename: no_rename,
    post_rename: ok_rename,
    pre_move: no_transfer,
    post_move: ok_transfer,
    pre_copy: no_transfer,
    post_copy: ok_transfer,
    pre_delete,
    post_delete,
    pre_new: no_new,
    post_new: ok_new,
    progress: ok_progress,
    reset_timer: ok0,
    pause_timer: ok0,
    resume_timer: ok0,
};

/// An item we put in the Recycle Bin. Both fields are plain paths, so this
/// can be written to an undo journal and used after a restart.
#[derive(Debug, Clone)]
pub struct Trashed {
    pub original: PathBuf,
    pub recycled: PathBuf,
}

fn check(step: &str, hr: Hr) -> io::Result<()> {
    if hr < 0 {
        return Err(io::Error::other(format!("{step}: HRESULT {:#010x}", hr as u32)));
    }
    Ok(())
}

/// `path` is an absolute path without the `\\?\` prefix.
pub fn trash(path: &Path) -> io::Result<Trashed> {
    run(path, true)
}

/// The same call with the pre-delete check switched off. Exists only so the
/// tests can show what the check prevents. Destructive; Sandbox only.
pub fn trash_without_check(path: &Path) -> io::Result<Trashed> {
    assert_eq!(std::env::var("USERNAME").as_deref(), Ok("WDAGUtilityAccount"), "Sandbox only");
    run(path, false)
}

/// A second name (hard link) for a file, held while Windows works on it. If
/// Windows deletes the file instead of recycling it, the data is still here.
struct SafetyLink {
    link: PathBuf,
}

impl SafetyLink {
    /// `None` for folders and links: there is nothing to protect them with.
    fn for_file(path: &Path) -> io::Result<Option<Self>> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        if !fs::symlink_metadata(path)?.is_file() {
            return Ok(None);
        }
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let link = path.with_file_name(format!(".steward-keep-{}-{n}", std::process::id()));
        fs::hard_link(path, &link)?;
        Ok(Some(SafetyLink { link }))
    }

    fn put_back(&self, path: &Path) -> io::Result<()> {
        let from = fs::canonicalize(&self.link)?;
        let name = path.file_name().ok_or_else(|| io::Error::other("no file name"))?;
        move_no_replace(&from, &from.with_file_name(name))
    }
}

fn run(path: &Path, guard: bool) -> io::Result<Trashed> {
    let safety = if guard { SafetyLink::for_file(path)? } else { None };
    let result = perform(path, guard);
    let Some(safety) = safety else { return result };
    if result.is_err() && fs::symlink_metadata(path).is_err() {
        safety.put_back(path)?;
        return Err(io::Error::other("refused: Windows deleted the file instead of recycling it; it has been put back"));
    }
    fs::remove_file(&safety.link)?;
    result
}

fn perform(path: &Path, guard: bool) -> io::Result<Trashed> {
    // A fresh thread, so COM is initialised single-threaded as the shell requires.
    let path = path.to_path_buf();
    std::thread::spawn(move || unsafe {
        check("CoInitializeEx", CoInitializeEx(ptr::null_mut(), 0x2))?;
        let result = trash_in_apartment(&path, guard);
        CoUninitialize();
        result
    })
    .join()
    .unwrap()
}

unsafe fn trash_in_apartment(path: &Path, guard: bool) -> io::Result<Trashed> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut item: Obj = ptr::null_mut();
    check("SHCreateItemFromParsingName", unsafe {
        SHCreateItemFromParsingName(wide.as_ptr(), ptr::null_mut(), &IID_SHELL_ITEM, &mut item)
    })?;
    let mut operation: Obj = ptr::null_mut();
    if let Err(e) = check("CoCreateInstance", unsafe {
        CoCreateInstance(&CLSID_FILE_OPERATION, ptr::null_mut(), 0x17, &IID_FILE_OPERATION, &mut operation)
    }) {
        unsafe { release(item) };
        return Err(e);
    }

    let mut sink = Sink {
        vtable: &VTABLE,
        expected: path.to_path_buf(),
        guard,
        offered: None,
        veto: None,
        result: None,
        recycled: None,
    };
    let performed = unsafe {
        let set_flags: unsafe extern "system" fn(Obj, u32) -> Hr = std::mem::transmute(method(operation, 5));
        let delete: unsafe extern "system" fn(Obj, Obj, *mut Sink) -> Hr = std::mem::transmute(method(operation, 18));
        let perform: unsafe extern "system" fn(Obj) -> Hr = std::mem::transmute(method(operation, 21));
        let performed = check("SetOperationFlags", set_flags(operation, FOF_NO_UI | FOFX_EARLYFAILURE | FOFX_RECYCLEONDELETE))
            .and_then(|()| check("DeleteItem", delete(operation, item, &mut sink)))
            .and_then(|()| check("PerformOperations", perform(operation)));
        release(operation);
        release(item);
        performed
    };

    if let Some(reason) = sink.veto {
        return Err(io::Error::other(format!("refused: {reason}")));
    }
    performed?;
    match (sink.result, sink.recycled) {
        (Some(hr), Some(recycled)) if hr >= 0 => Ok(Trashed { original: path.to_path_buf(), recycled }),
        (Some(hr), None) if hr >= 0 => Err(io::Error::other("deleted, but Windows returned no Recycle Bin item")),
        (Some(hr), _) => check("delete", hr).map(|()| unreachable!()),
        (None, _) => Err(io::Error::other("Windows never reported a result for the item")),
    }
}

/// The `$I` file that holds the metadata for a `$R` item.
pub fn info_path(recycled: &Path) -> Option<PathBuf> {
    let name = recycled.file_name()?.to_str()?.strip_prefix("$R")?;
    Some(recycled.with_file_name(format!("$I{name}")))
}

/// The original path recorded in a version 2 `$I` file.
pub fn recorded_original(info: &Path) -> io::Result<PathBuf> {
    let bytes = fs::read(info)?;
    let bad = || io::Error::other("unrecognised $I file");
    if bytes.len() < 28 || bytes[..8] != 2u64.to_le_bytes() {
        return Err(bad());
    }
    let count = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let data = bytes.get(28..28 + count * 2).ok_or_else(bad)?;
    let units: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    Ok(PathBuf::from(OsString::from_wide(&units)))
}

/// Puts exactly this item back. Refuses if the Recycle Bin entry is gone or
/// records a different origin, or if anything now exists at the original path.
pub fn restore(item: &Trashed) -> io::Result<()> {
    let info = info_path(&item.recycled).ok_or_else(|| io::Error::other("not a $R path"))?;
    if recorded_original(&info)?.as_os_str() != item.original.as_os_str() {
        return Err(io::Error::other("the Recycle Bin entry is for a different file"));
    }
    move_no_replace(&item.recycled, &item.original)?;
    fs::remove_file(&info)
}
