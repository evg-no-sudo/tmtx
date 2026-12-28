// SPDX-License-Identifier: GPL-3.0-or-later
//! mpv 0.29 and 0.32 have no software render context. Read the current
//! frame from the null video output into memory using the client.h node API.
use super::{ERROR, Ptr, Result, Str};
use eframe::egui;
use std::{ffi::CStr, ptr::null_mut, time::Instant};

#[repr(C)]
union Value {
    string: Str,
    integer: i64,
    list: *mut List,
    bytes: *mut Bytes,
}
#[repr(C)]
struct Node {
    value: Value,
    format: i32,
}
#[repr(C)]
struct List {
    count: i32,
    values: *mut Node,
    keys: *mut Str,
}
#[repr(C)]
struct Bytes {
    data: *const u8,
    size: usize,
}

pub(super) struct Api {
    command: unsafe extern "C" fn(Ptr, *mut Node, *mut Node) -> i32,
    free: unsafe extern "C" fn(*mut Node),
}
impl Api {
    pub(super) unsafe fn load(lib: &libloading::Library) -> Option<Self> {
        // SAFETY: libmpv.so.1 exports these signatures and is kept loaded by the caller.
        unsafe {
            Some(Self {
                command: *lib.get(b"mpv_command_node").ok()?,
                free: *lib.get(b"mpv_free_node_contents").ok()?,
            })
        }
    }

    pub(super) fn frame(
        &self,
        handle: Ptr,
        last: &mut Option<Instant>,
    ) -> Result<Option<egui::ColorImage>> {
        if last.is_some_and(|t| t.elapsed().as_millis() < 33) {
            return Ok(None);
        }
        *last = Some(Instant::now());
        let mut args = [c"screenshot-raw", c"video"].map(|s| Node {
            value: Value { string: s.as_ptr() },
            format: 1, // MPV_FORMAT_STRING
        });
        let mut list = List {
            count: 2,
            values: args.as_mut_ptr(),
            keys: null_mut(),
        };
        let mut command = Node {
            value: Value { list: &mut list },
            format: 7,
        };
        let mut result = Node {
            value: Value { integer: 0 },
            format: 0,
        };
        // SAFETY: the command is synchronous, its input lives on this thread.
        // On success the result is owned by mpv until mpv_free_node_contents.
        unsafe {
            if (self.command)(handle, &mut command, &mut result) < 0 {
                // No frame during preroll or a seek.
                return Ok(None);
            }
            let image = read_image(&result);
            (self.free)(&mut result);
            image.map(Some)
        }
    }
}

unsafe fn read_image(result: &Node) -> Result<egui::ColorImage> {
    if result.format != 8 {
        return Err(ERROR);
    } // MPV_FORMAT_NODE_MAP
    // SAFETY: libmpv supplies a map with count key/value pairs, C string
    // keys and typed values. Check the discriminant before reading each union.
    unsafe {
        let map = result.value.list.as_ref().ok_or(ERROR)?;
        if !(5..=32).contains(&map.count) || map.keys.is_null() || map.values.is_null() {
            return Err(ERROR);
        }
        let field = |key: &CStr, format| {
            for i in 0..map.count as usize {
                let name = *map.keys.add(i);
                let node = &*map.values.add(i);
                if !name.is_null() && CStr::from_ptr(name) == key && node.format == format {
                    return Ok(&node.value);
                }
            }
            Err(ERROR)
        };
        let format = field(c"format", 1)?.string;
        if format.is_null() || CStr::from_ptr(format) != c"bgr0" {
            return Err(ERROR);
        }
        let bytes = field(c"data", 9)?.bytes.as_ref().ok_or(ERROR)?;
        if bytes.data.is_null() || bytes.size > 16 * 1024 * 1024 {
            return Err(ERROR);
        }
        convert(
            field(c"w", 4)?.integer,
            field(c"h", 4)?.integer,
            field(c"stride", 4)?.integer,
            std::slice::from_raw_parts(bytes.data, bytes.size),
        )
    }
}

fn convert(w: i64, h: i64, stride: i64, bytes: &[u8]) -> Result<egui::ColorImage> {
    if !(1..=2048).contains(&w)
        || !(1..=2048).contains(&h)
        || !(4 * w..=16384).contains(&stride)
        || stride * h > bytes.len() as i64
    {
        return Err(ERROR);
    }
    let pixels = bytes
        .chunks_exact(stride as usize)
        .take(h as usize)
        .flat_map(|row| row[..4 * w as usize].chunks_exact(4))
        .map(|px| egui::Color32::from_rgb(px[2], px[1], px[0]))
        .collect();
    Ok(egui::ColorImage::new([w as usize, h as usize], pixels))
}

#[test]
fn legacy_frame_validates_bounds_and_ignores_padding() {
    let image = convert(
        1,
        2,
        8,
        &[0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0],
    )
    .unwrap();
    assert_eq!(image.pixels, [egui::Color32::RED, egui::Color32::GREEN]);
    assert!(convert(1, 1, 3, &[0; 4]).is_err());
    assert!(convert(1, 1, 4, &[0; 3]).is_err());
    assert!(convert(i64::MAX, 1, 4, &[]).is_err());
    assert!(convert(1, -1, 4, &[]).is_err());
}
