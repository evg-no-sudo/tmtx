// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only seekable input for libmpv on Windows. The source stays in memory.
use super::{Ptr, c_char};
use std::sync::Arc;
pub(super) type Input = Arc<[u8]>;
pub(super) type Open = unsafe extern "C" fn(Ptr, *mut c_char, *mut Info) -> i32;

// mpv/stream_cb.h. mpv serializes all operations on a single stream except
// cancellation, for which we register no handler. Each open gets a new cursor.
#[repr(C)]
pub(super) struct Info {
    cookie: Ptr,
    read: unsafe extern "C" fn(Ptr, *mut u8, u64) -> i64,
    seek: unsafe extern "C" fn(Ptr, i64) -> i64,
    size: unsafe extern "C" fn(Ptr) -> i64,
    close: unsafe extern "C" fn(Ptr),
    cancel: Option<unsafe extern "C" fn(Ptr)>,
}
struct Cursor {
    bytes: Input,
    pos: usize,
}
pub(super) unsafe extern "C" fn open(data: Ptr, _: *mut c_char, out: *mut Info) -> i32 {
    // SAFETY: Decoder owns the boxed Arc through mpv_terminate_destroy.
    let bytes = unsafe { &*data.cast::<Input>() }.clone();
    let cookie = Box::into_raw(Box::new(Cursor { bytes, pos: 0 })).cast();
    unsafe {
        out.write(Info {
            cookie,
            read,
            seek,
            size,
            close,
            cancel: None,
        })
    };
    0
}
unsafe extern "C" fn read(data: Ptr, dst: *mut u8, n: u64) -> i64 {
    let c = unsafe { &mut *data.cast::<Cursor>() };
    let len = (n as usize).min(c.bytes.len() - c.pos);
    if len != 0 {
        // SAFETY: mpv supplies n writable bytes distinct from our private slice.
        unsafe { std::ptr::copy_nonoverlapping(c.bytes.as_ptr().add(c.pos), dst, len) };
        c.pos += len;
    }
    len as i64
}
unsafe extern "C" fn seek(data: Ptr, pos: i64) -> i64 {
    let c = unsafe { &mut *data.cast::<Cursor>() };
    if pos < 0 || pos > c.bytes.len() as i64 {
        return -1;
    }
    c.pos = pos as usize;
    pos
}
unsafe extern "C" fn size(data: Ptr) -> i64 {
    unsafe { &*data.cast::<Cursor>() }.bytes.len() as i64
}
unsafe extern "C" fn close(data: Ptr) {
    // SAFETY: mpv calls close exactly once after the last operation.
    drop(unsafe { Box::from_raw(data.cast::<Cursor>()) });
}
