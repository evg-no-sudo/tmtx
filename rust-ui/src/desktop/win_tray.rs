// SPDX-License-Identifier: GPL-3.0-or-later
//! A hidden top-level window receives Explorer's TaskbarCreated broadcast.
// Winit pumps it on the UI thread, including while the chat window is closed.
use super::{
    AVAILABLE, FAILED, HIDDEN, HIDE, NOTIFY, QUIT, SHOW, TRAY_STATE, UNAVAILABLE, action, icon,
    tray_available, tray_title, wake,
};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering::SeqCst};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const CALLBACK: u32 = WM_APP + 10;
const REFRESH: u32 = WM_APP + 11;
const ALERT: u32 = WM_APP + 12;
const CALL_ALERT: u32 = WM_APP + 13;
const RETRY: usize = 1;
static WINDOW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
static CREATED: AtomicU32 = AtomicU32::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);

fn post(message: u32) {
    let hwnd = WINDOW.load(SeqCst);
    if !hwnd.is_null() {
        // SAFETY: all messages are pointer-free and private to this receiver.
        unsafe {
            PostMessageW(hwnd, message, 0, 0);
        }
    }
}
pub(super) fn unread(count: u64) {
    if COUNT.swap(count, SeqCst) != count {
        refresh();
    }
}
pub(super) fn refresh() {
    post(REFRESH);
}
pub(super) fn alert(call: bool) {
    post(if call { CALL_ALERT } else { ALERT });
}

fn wide(text: &str, dst: &mut [u16]) {
    dst.fill(0);
    let mut i = 0;
    for c in text.chars() {
        if i + c.len_utf16() >= dst.len() {
            break;
        }
        i += c.encode_utf16(&mut dst[i..]).len();
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn register(hwnd: HWND, add: bool) {
    let n = COUNT.load(SeqCst);
    let mut info = data(hwnd);
    info.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    info.uCallbackMessage = CALLBACK;
    wide(&tray_title(n), &mut info.szTip);
    let mut png = std::io::Cursor::new(Vec::new());
    if icon(n).write_to(&mut png, image::ImageFormat::Png).is_err() {
        return;
    }
    let bytes = png.into_inner();
    // SAFETY: CreateIconFromResourceEx consumes the PNG synchronously. Explorer
    // copies the icon, so the local HICON is released on both success and failure.
    let ok = unsafe {
        info.hIcon = CreateIconFromResourceEx(
            bytes.as_ptr(),
            bytes.len() as u32,
            1,
            0x30000,
            0,
            0,
            LR_DEFAULTCOLOR,
        );
        if info.hIcon.is_null() {
            false
        } else {
            let op = if add { NIM_ADD } else { NIM_MODIFY };
            let ok = Shell_NotifyIconW(op, &info) != 0
                || Shell_NotifyIconW(if add { NIM_MODIFY } else { NIM_ADD }, &info) != 0;
            DestroyIcon(info.hIcon);
            ok
        }
    };
    // SAFETY: timer belongs to the calling thread's receiver and has no callback.
    unsafe {
        if ok {
            KillTimer(hwnd, RETRY);
        } else {
            SetTimer(hwnd, RETRY, 3000, None);
        }
    }
    let state = if ok { AVAILABLE } else { UNAVAILABLE };
    if TRAY_STATE.swap(state, SeqCst) != state {
        wake();
    }
}

fn notify(hwnd: HWND, call: bool) {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if !NOTIFY.load(SeqCst) {
        return;
    }
    let Ok(mut last) = LAST.try_lock() else {
        return;
    };
    if !call && last.is_some_and(|t| t.elapsed().as_secs() < 2) {
        return;
    }
    *last = Some(std::time::Instant::now());
    drop(last);
    let mut info = data(hwnd);
    info.uFlags = NIF_INFO | NIF_REALTIME;
    info.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    wide("TMTX", &mut info.szInfoTitle);
    wide(
        if call {
            gettext!("Входящий звонок")
        } else {
            gettext!("Новое сообщение")
        },
        &mut info.szInfo,
    );
    // SAFETY: both inline strings are terminated, no chat content is exposed.
    FAILED.store(unsafe { Shell_NotifyIconW(NIM_MODIFY, &info) } == 0, SeqCst);
}

fn menu(hwnd: HWND) {
    // SAFETY: the popup is owned and destroyed on the receiver thread. The OS
    // copies labels during AppendMenuW and returns the selected command ID.
    unsafe {
        let popup = CreatePopupMenu();
        if popup.is_null() {
            return;
        }
        for (id, text) in [
            (SHOW, gettext!("Показать TMTX")),
            (HIDE, gettext!("Скрыть в трей")),
            (QUIT, gettext!("Завершить работу")),
        ] {
            if id == HIDE && HIDDEN.load(SeqCst) {
                continue;
            }
            let label: Vec<_> = text.encode_utf16().chain([0]).collect();
            AppendMenuW(popup, MF_STRING, id as usize, label.as_ptr());
        }
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(popup);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        if id != 0 {
            action(id as u8);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        CALLBACK if wp == 1 => match lp as u32 {
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => action(SHOW),
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        REFRESH => register(hwnd, !tray_available()),
        ALERT | CALL_ALERT => notify(hwnd, msg == CALL_ALERT),
        WM_TIMER if wp == RETRY => register(hwnd, true),
        m if m != 0 && m == CREATED.load(SeqCst) => register(hwnd, true),
        WM_CLOSE => action(QUIT),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

pub struct TrayWindow(HWND);
impl TrayWindow {
    pub fn new() -> Self {
        const CLASS: *const u16 = w!("TMTX.Tray");
        // SAFETY: the class, function and UTF-16 literals live until process exit.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), SeqCst);
            if RegisterClassW(&class) == 0 {
                null_mut()
            } else {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    CLASS,
                    CLASS,
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                )
            }
        };
        WINDOW.store(hwnd, SeqCst);
        if hwnd.is_null() {
            TRAY_STATE.store(UNAVAILABLE, SeqCst);
        } else {
            register(hwnd, true);
        }
        Self(hwnd)
    }
}
impl Drop for TrayWindow {
    fn drop(&mut self) {
        WINDOW.store(null_mut(), SeqCst);
        if !self.0.is_null() {
            // SAFETY: this non-Send owner outlives all chat windows on this thread.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(self.0));
                DestroyWindow(self.0);
            }
        }
    }
}
#[test]
fn tooltip_truncates_at_character_boundary() {
    let mut s = [0u16; 4];
    wide("я🐈!", &mut s);
    assert_eq!(String::from_utf16(&s).unwrap(), "я🐈\0");
    wide("ab🐈", &mut s);
    assert_eq!(s, [97, 98, 0, 0]);
}
