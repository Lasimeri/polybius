//! An open XKS-Memory store: the safe owner of the C handle.

use std::ffi::{CStr, CString};
use std::fmt;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::NonNull;

use crate::ffi;

/// A failed call into the memory core: its status and the core's own message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The status (`ffi::XKSM_E...`).
    pub status: i32,
    /// What the core says about it.
    pub message: String,
}

impl Error {
    /// An error of this crate's own making (a bad name, a path that cannot be used).
    pub fn invalid(message: impl Into<String>) -> Error {
        Error {
            status: ffi::XKSM_EINVAL,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (status {})", self.message, self.status)
    }
}

impl std::error::Error for Error {}

/// An open store. Closing happens on drop.
pub struct Store {
    raw: NonNull<ffi::xksm>,
}

// SAFETY: the handle owns its SQLite connections and its worker pools and holds no reference to
// the thread that opened it; it may move to another thread. It is not `Sync`: one thread at a
// time calls into it.
unsafe impl Send for Store {}

impl Store {
    /// Opens the store at `path`, creating or migrating it.
    pub fn open(path: &Path) -> Result<Store, Error> {
        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| Error::invalid("the store path holds a NUL byte"))?;
        let mut raw: *mut ffi::xksm = std::ptr::null_mut();
        // SAFETY: `c_path` is NUL-terminated and lives across the call; `raw` is a valid place
        // for the handle.
        let status = unsafe { ffi::xksm_open(c_path.as_ptr(), &mut raw) };
        if status != ffi::XKSM_OK {
            let message = format!("{}: {}", path.display(), message_of(raw));
            // SAFETY: `raw` is the handle `xksm_open` left (possibly null, which close accepts).
            unsafe { ffi::xksm_close(raw) };
            return Err(Error { status, message });
        }
        NonNull::new(raw)
            .map(|raw| Store { raw })
            .ok_or_else(|| Error::invalid("the core returned no handle"))
    }

    /// The C handle, for calls of this crate.
    pub(crate) fn raw(&self) -> *mut ffi::xksm {
        self.raw.as_ptr()
    }

    /// The error of a failed call on this store.
    pub(crate) fn error(&self, status: i32) -> Error {
        Error {
            status,
            message: message_of(self.raw.as_ptr()),
        }
    }

    /// The version of the core library, such as `0.2.0`.
    pub fn version() -> String {
        // SAFETY: the function returns a pointer to a static NUL-terminated string.
        unsafe { CStr::from_ptr(ffi::xksm_version()) }
            .to_string_lossy()
            .into_owned()
    }

    /// The schema version of the store.
    pub fn schema_version(&self) -> i32 {
        // SAFETY: the handle is open.
        unsafe { ffi::xksm_schema_version(self.raw.as_ptr()) }
    }

    /// The active memories of a namespace, or of the whole store, counted now.
    pub fn memory_count(&self, ns: Option<&CStr>) -> i64 {
        let ns = ns.map_or(std::ptr::null(), CStr::as_ptr);
        // SAFETY: the handle is open; `ns` is null or NUL-terminated and lives across the call.
        unsafe { ffi::xksm_memory_count(self.raw.as_ptr(), ns) }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: the handle is open and is not used after this.
        unsafe { ffi::xksm_close(self.raw.as_ptr()) };
    }
}

fn message_of(raw: *const ffi::xksm) -> String {
    // SAFETY: `xksm_errmsg` accepts a null handle and never returns null; the string belongs
    // to the handle (or is static) and is copied before any other call.
    unsafe { CStr::from_ptr(ffi::xksm_errmsg(raw)) }
        .to_string_lossy()
        .into_owned()
}
