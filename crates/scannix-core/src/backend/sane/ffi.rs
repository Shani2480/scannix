//! The SANE C API, loaded at run time with libloading so Scannix starts (and keeps its other
//! backends) on systems without SANE installed. Constants mirror sane.h, some unused.
#![allow(dead_code)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::{Arc, Mutex, OnceLock};

use libloading::Library;

pub type Status = i32;
pub type Handle = *mut c_void;

pub const STATUS_GOOD: Status = 0;
pub const STATUS_UNSUPPORTED: Status = 1;
pub const STATUS_CANCELLED: Status = 2;
pub const STATUS_DEVICE_BUSY: Status = 3;
pub const STATUS_INVAL: Status = 4;
pub const STATUS_EOF: Status = 5;
pub const STATUS_JAMMED: Status = 6;
pub const STATUS_NO_DOCS: Status = 7;
pub const STATUS_COVER_OPEN: Status = 8;

pub const TYPE_BOOL: i32 = 0;
pub const TYPE_INT: i32 = 1;
pub const TYPE_FIXED: i32 = 2;
pub const TYPE_STRING: i32 = 3;

pub const UNIT_MM: i32 = 3;

pub const CAP_SOFT_SELECT: i32 = 1;
pub const CAP_HARD_SELECT: i32 = 1 << 1;
pub const CAP_INACTIVE: i32 = 1 << 5;

pub const CONSTRAINT_RANGE: i32 = 1;
pub const CONSTRAINT_WORD_LIST: i32 = 2;
pub const CONSTRAINT_STRING_LIST: i32 = 3;

pub const ACTION_GET: i32 = 0;
pub const ACTION_SET: i32 = 1;

pub const FRAME_GRAY: i32 = 0;
pub const FRAME_RGB: i32 = 1;
pub const FRAME_RED: i32 = 2;
pub const FRAME_GREEN: i32 = 3;
pub const FRAME_BLUE: i32 = 4;

pub fn fixed_to_f(w: i32) -> f64 {
    w as f64 / 65536.0
}

pub fn f_to_fixed(v: f64) -> i32 {
    (v * 65536.0).round() as i32
}

#[repr(C)]
pub struct RawDevice {
    pub name: *const c_char,
    pub vendor: *const c_char,
    pub model: *const c_char,
    pub kind: *const c_char,
}

#[repr(C)]
pub struct RawOption {
    pub name: *const c_char,
    pub title: *const c_char,
    pub desc: *const c_char,
    pub kind: i32,
    pub unit: i32,
    pub size: i32,
    pub cap: i32,
    pub constraint_type: i32,
    pub constraint: *const c_void,
}

#[repr(C)]
pub struct RawRange {
    pub min: i32,
    pub max: i32,
    pub quant: i32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct Parameters {
    pub format: i32,
    pub last_frame: i32,
    pub bytes_per_line: i32,
    pub pixels_per_line: i32,
    pub lines: i32,
    pub depth: i32,
}

type AuthCb = Option<unsafe extern "C" fn(*const c_char, *mut c_char, *mut c_char)>;

/// Function pointers out of libsane. The `Library` stays loaded for the life of the process.
pub struct Lib {
    _lib: Library,
    pub get_devices: unsafe extern "C" fn(*mut *const *const RawDevice, i32) -> Status,
    pub open: unsafe extern "C" fn(*const c_char, *mut Handle) -> Status,
    pub close: unsafe extern "C" fn(Handle),
    pub get_option_descriptor: unsafe extern "C" fn(Handle, i32) -> *const RawOption,
    pub control_option: unsafe extern "C" fn(Handle, i32, i32, *mut c_void, *mut i32) -> Status,
    pub get_parameters: unsafe extern "C" fn(Handle, *mut Parameters) -> Status,
    pub start: unsafe extern "C" fn(Handle) -> Status,
    pub read: unsafe extern "C" fn(Handle, *mut u8, i32, *mut i32) -> Status,
    pub cancel: unsafe extern "C" fn(Handle),
    pub strstatus: unsafe extern "C" fn(Status) -> *const c_char,
    /// Most backends aren't thread-safe: every call except `read` and `cancel` goes through this.
    pub lock: Mutex<()>,
}

// SAFETY: the function pointers are plain C functions; calls are serialised by `lock` (or are
// `sane_read` on a handle owned by one job, and `sane_cancel`, which SANE allows asynchronously).
unsafe impl Send for Lib {}
unsafe impl Sync for Lib {}

impl Lib {
    pub fn status_text(&self, s: Status) -> String {
        // SAFETY: sane_strstatus returns a static string for any status.
        unsafe {
            let p = (self.strstatus)(s);
            if p.is_null() { format!("SANE status {s}") } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    }
}

static LIB: OnceLock<Result<Arc<Lib>, String>> = OnceLock::new();

/// Load and initialise libsane once. `Err` explains why SANE isn't available.
pub fn lib() -> Result<Arc<Lib>, String> {
    LIB.get_or_init(load).clone()
}

fn load() -> Result<Arc<Lib>, String> {
    // SAFETY: loading libsane runs its constructors; it's a well-known system library.
    let lib = unsafe { Library::new("libsane.so.1").or_else(|_| Library::new("libsane.so")) }
        .map_err(|e| format!("SANE isn't installed ({e})"))?;
    macro_rules! sym {
        ($name:literal) => {
            // SAFETY: the symbol types match sane.h for SANE 1.x.
            *unsafe { lib.get($name) }.map_err(|e| format!("libsane is missing a function: {e}"))?
        };
    }
    let init: unsafe extern "C" fn(*mut i32, AuthCb) -> Status = sym!(b"sane_init\0");
    let l = Lib {
        get_devices: sym!(b"sane_get_devices\0"),
        open: sym!(b"sane_open\0"),
        close: sym!(b"sane_close\0"),
        get_option_descriptor: sym!(b"sane_get_option_descriptor\0"),
        control_option: sym!(b"sane_control_option\0"),
        get_parameters: sym!(b"sane_get_parameters\0"),
        start: sym!(b"sane_start\0"),
        read: sym!(b"sane_read\0"),
        cancel: sym!(b"sane_cancel\0"),
        strstatus: sym!(b"sane_strstatus\0"),
        lock: Mutex::new(()),
        _lib: lib,
    };
    let mut version = 0;
    // SAFETY: called once, before any other SANE call; no auth callback.
    let s = unsafe { init(&mut version, None) };
    if s != STATUS_GOOD {
        return Err(format!("SANE couldn't start: {}", l.status_text(s)));
    }
    if (version >> 24) & 0xff != 1 {
        return Err(format!("unsupported SANE version {}", (version >> 24) & 0xff));
    }
    Ok(Arc::new(l))
}

/// A C string pointer as an owned String ("" for null).
pub fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        // SAFETY: SANE gives NUL-terminated strings that live at least as long as the call.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}
