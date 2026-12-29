// SPDX-License-Identifier: GPL-3.0-or-later
//! Narrow binding to libmpv. The decoder owns the input until mpv shuts down.
use crate::media::input::container;
#[cfg(unix)]
use {
    crate::media::input::memory_file,
    std::{fs::File, os::fd::AsRawFd},
};
#[cfg(windows)]
mod stream;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    sync::OnceLock,
};

#[cfg(feature = "mpv1")]
mod legacy;
#[cfg(feature = "mpv1")]
const LIBRARY: &str = "libmpv.so.1";
#[cfg(all(unix, not(feature = "mpv1")))]
const LIBRARY: &str = "libmpv.so.2";

type Ptr = *mut c_void;
type Str = *const c_char;
#[cfg(not(feature = "mpv1"))]
#[repr(C)]
struct Param(i32, Ptr);

macro_rules! api {
    ($($(#[$attr:meta])* $name:ident: $sig:ty),+ $(,)?) => {
        struct Api { _library: libloading::Library,
            #[cfg(feature = "mpv1")]
            legacy: legacy::Api,
            $($(#[$attr])* $name: $sig,)+ }
        impl Api {
            fn load() -> Option<Self> {
                // SAFETY: signatures from libmpv client.h and render.h.
                // Keep the library loaded for the lifetime of every function pointer.
                unsafe {
                    #[cfg(unix)]
                    let library = libloading::Library::new(LIBRARY).ok()?;
                    #[cfg(windows)]
                    let library:libloading::Library = libloading::os::windows::Library::load_with_flags(
                        std::env::current_exe().ok()?.with_file_name("libmpv-2.dll"),
                        0x100 | 0x800, // Search only the DLL directory and System32.
                    ).ok()?.into();
                    Some(Self {
                        #[cfg(feature = "mpv1")]
                        legacy: legacy::Api::load(&library)?,
                        $($(#[$attr])* $name: *library.get::<$sig>(stringify!($name).as_bytes()).ok()?,)+
                        _library: library,
                    })
                }
            }
        }
    };
}
api! {
    #[cfg(windows)]
    mpv_stream_cb_add_ro: unsafe extern "C" fn(Ptr,Str,Ptr,stream::Open) -> i32,
    mpv_create: unsafe extern "C" fn() -> Ptr,
    mpv_set_option_string: unsafe extern "C" fn(Ptr, Str, Str) -> i32,
    mpv_initialize: unsafe extern "C" fn(Ptr) -> i32,
    mpv_command: unsafe extern "C" fn(Ptr, *const Str) -> i32,
    mpv_set_property_string: unsafe extern "C" fn(Ptr, Str, Str) -> i32,
    mpv_get_property: unsafe extern "C" fn(Ptr, Str, i32, Ptr) -> i32,
    mpv_wait_event: unsafe extern "C" fn(Ptr, f64) -> *const i32,
    #[cfg(not(feature = "mpv1"))]
    mpv_render_context_create: unsafe extern "C" fn(*mut Ptr, Ptr, *mut Param) -> i32,
    #[cfg(not(feature = "mpv1"))]
    mpv_render_context_update: unsafe extern "C" fn(Ptr) -> u64,
    #[cfg(not(feature = "mpv1"))]
    mpv_render_context_render: unsafe extern "C" fn(Ptr, *mut Param) -> i32,
    #[cfg(not(feature = "mpv1"))]
    mpv_render_context_free: unsafe extern "C" fn(Ptr),
    mpv_terminate_destroy: unsafe extern "C" fn(Ptr),
}

pub(super) struct Decoder {
    api: &'static Api,
    handle: Ptr,
    #[cfg(not(feature = "mpv1"))]
    renderer: Ptr,
    #[cfg(feature = "mpv1")]
    video: bool,
    #[cfg(feature = "mpv1")]
    last: Option<std::time::Instant>,
    #[cfg(unix)]
    _input: File,
    #[cfg(windows)]
    _input: Box<stream::Input>,
}

const ERROR: &str =
    gettext_noop!("Не удалось открыть запись. Проверьте формат и устройство звука.");
type Result<T> = std::result::Result<T, &'static str>;
fn check(value: i32) -> Result<()> {
    (value >= 0)
        .then_some(())
        .ok_or(crate::i18n::gettext(ERROR))
}

impl Decoder {
    pub fn open(data: &[u8], video: bool) -> Result<Self> {
        let format = container(data).ok_or(gettext!(
            "Формат записи не поддерживается. Можно сохранить файл."
        ))?;
        static API: OnceLock<Option<Api>> = OnceLock::new();
        let api = API.get_or_init(Api::load).as_ref().ok_or(gettext!(
            "Не удалось загрузить системную библиотеку libmpv."
        ))?;
        #[cfg(unix)]
        let input = memory_file(data).map_err(|_| crate::i18n::gettext(ERROR))?;
        #[cfg(windows)]
        let input = Box::new(stream::Input::from(data));
        #[cfg(windows)]
        let path = c"tmtx://media";
        #[cfg(unix)]
        let path = CString::new(format!("/proc/self/fd/{}", input.as_raw_fd())).unwrap();
        // SAFETY: all options and the command are synchronous. Buffers and
        // NUL-terminated strings stay valid until each call returns.
        unsafe {
            let handle = (api.mpv_create)();
            if handle.is_null() {
                return Err(crate::i18n::gettext(ERROR));
            }
            let decoder = Self {
                api,
                handle,
                #[cfg(not(feature = "mpv1"))]
                renderer: std::ptr::null_mut(),
                #[cfg(feature = "mpv1")]
                video,
                #[cfg(feature = "mpv1")]
                last: None,
                _input: input,
            };
            for (name, value) in [
                (c"config", c"no"),
                (c"load-scripts", c"no"),
                (c"ytdl", c"no"),
                (c"sub-auto", c"no"),
                (c"audio-file-auto", c"no"),
                (c"sid", c"no"),
                (c"demuxer", c"lavf"),
                (c"demuxer-lavf-format", format),
                (c"demuxer-lavf-o", c"protocol_whitelist=none"),
                (c"keep-open", c"yes"),
                (c"osc", c"no"),
                (c"osd-level", c"0"),
                #[cfg(not(feature = "mpv1"))]
                (c"vo", c"libmpv"),
                #[cfg(feature = "mpv1")]
                (c"vo", c"null"),
                #[cfg(feature = "mpv1")]
                (c"vf", c"scale=512:288"),
                (c"vid", if video { c"auto" } else { c"no" }),
            ] {
                check((api.mpv_set_option_string)(
                    handle,
                    name.as_ptr(),
                    value.as_ptr(),
                ))?;
            }
            check((api.mpv_initialize)(handle))?;
            #[cfg(windows)]
            check((api.mpv_stream_cb_add_ro)(
                handle,
                c"tmtx".as_ptr(),
                std::ptr::from_ref(&*decoder._input).cast_mut().cast(),
                stream::open,
            ))?;
            #[cfg(not(feature = "mpv1"))]
            let mut decoder = decoder;
            #[cfg(not(feature = "mpv1"))]
            if video {
                let mut params = [
                    Param(1, c"sw".as_ptr().cast_mut().cast()),
                    Param(0, std::ptr::null_mut()),
                ];
                let mut renderer = std::ptr::null_mut();
                check((api.mpv_render_context_create)(
                    &mut renderer,
                    handle,
                    params.as_mut_ptr(),
                ))?;
                decoder.renderer = renderer;
            }
            let args = [c"loadfile".as_ptr(), path.as_ptr(), std::ptr::null()];
            check((api.mpv_command)(handle, args.as_ptr()))?;
            Ok(decoder)
        }
    }

    pub fn loaded(&self, ready: &mut bool) -> Result<()> {
        // The first field of mpv_event is the event id. Read it before the next call.
        loop {
            let id = unsafe { *(self.api.mpv_wait_event)(self.handle, 0.) };
            match id {
                0 => return Ok(()),
                1 | 7 => return Err(crate::i18n::gettext(ERROR)), // shutdown or unexpected end (keep-open)
                8 => *ready = true,                               // file loaded
                _ => (),
            }
        }
    }
    pub fn set(&self, name: &CStr, value: &str) -> Result<()> {
        let value = CString::new(value).map_err(|_| crate::i18n::gettext(ERROR))?;
        check(unsafe {
            (self.api.mpv_set_property_string)(self.handle, name.as_ptr(), value.as_ptr())
        })
    }
    pub fn number(&self, name: &CStr) -> Option<f64> {
        let mut n = 0.0_f64;
        // MPV_FORMAT_DOUBLE writes one double on success.
        let rc = unsafe {
            (self.api.mpv_get_property)(self.handle, name.as_ptr(), 5, (&raw mut n).cast())
        };
        (rc >= 0 && n.is_finite()).then_some(n)
    }
    pub fn flag(&self, name: &CStr) -> bool {
        let mut n = 0_i32;
        // MPV_FORMAT_FLAG writes one int.
        let rc = unsafe {
            (self.api.mpv_get_property)(self.handle, name.as_ptr(), 3, (&raw mut n).cast())
        };
        rc >= 0 && n != 0
    }

    #[cfg(feature = "mpv1")]
    pub fn frame(&mut self) -> Result<Option<eframe::egui::ColorImage>> {
        if !self.video {
            return Ok(None);
        }
        self.api.legacy.frame(self.handle, &mut self.last)
    }

    #[cfg(not(feature = "mpv1"))]
    pub fn frame(&mut self) -> Result<Option<eframe::egui::ColorImage>> {
        if self.renderer.is_null()
            || unsafe { (self.api.mpv_render_context_update)(self.renderer) } & 1 == 0
        {
            return Ok(None);
        }
        const W: usize = 512;
        const H: usize = 288;
        let mut pixels = vec![0u32; W * H];
        let mut size = [W as i32, H as i32];
        let mut stride = W * 4;
        let mut params = [
            Param(17, size.as_mut_ptr().cast()),
            Param(18, c"rgb0".as_ptr().cast_mut().cast()),
            Param(19, (&raw mut stride).cast()),
            Param(20, pixels.as_mut_ptr().cast()),
            Param(0, std::ptr::null_mut()),
        ];
        // SAFETY: the aligned u32 buffer covers stride * H including padding.
        // mpv does not retain the buffer. Ignore the unused byte of RGB0.
        check(unsafe { (self.api.mpv_render_context_render)(self.renderer, params.as_mut_ptr()) })?;
        let pixels = pixels
            .into_iter()
            .map(|p| {
                let [r, g, b, _] = p.to_ne_bytes();
                eframe::egui::Color32::from_rgb(r, g, b)
            })
            .collect();
        Ok(Some(eframe::egui::ColorImage::new([W, H], pixels)))
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        // No other thread can use either handle. Free the renderer before core.
        unsafe {
            #[cfg(not(feature = "mpv1"))]
            if !self.renderer.is_null() {
                (self.api.mpv_render_context_free)(self.renderer);
            }
            (self.api.mpv_terminate_destroy)(self.handle);
        }
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires bundled libmpv, Ogg audio and MP4 video fixtures"]
fn windows_playback() {
    let dir = std::path::PathBuf::from(std::env::var_os("TMTX_MATRIX_FIXTURES").unwrap());
    for (name, video) in [("sample.ogg", false), ("video.mp4", true)] {
        let data = std::fs::read(dir.join(name)).unwrap();
        let mut d = Decoder::open(&data, video).unwrap();
        drop(data);
        let mut ready = false;
        let mut frame = false;
        let start = std::time::Instant::now();
        loop {
            d.loaded(&mut ready).unwrap();
            if ready {
                if video && let Some(im) = d.frame().unwrap() {
                    frame |= im.pixels.windows(2).any(|p| p[0] != p[1]);
                }
                if (!video || frame) && d.number(c"time-pos").unwrap_or(0.) > 0.1 {
                    break;
                }
            }
            assert!(
                start.elapsed().as_secs() < 15,
                "playback stalled for {name}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
