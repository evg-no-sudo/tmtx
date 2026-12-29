// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[cfg(windows)]
mod win_tray;
#[cfg(unix)]
use ksni::TrayMethods;
#[cfg(unix)]
use std::thread;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
    },
};

const SHOW: u8 = 1;
const HIDE: u8 = 2;
const QUIT: u8 = 3;
static ACTION: AtomicU8 = AtomicU8::new(0);
const STARTING: u8 = 0;
const UNAVAILABLE: u8 = 1;
const AVAILABLE: u8 = 2;
static TRAY_STATE: AtomicU8 = AtomicU8::new(STARTING);

fn tray_available() -> bool {
    TRAY_STATE.load(SeqCst) == AVAILABLE
}

static NOTIFY: AtomicBool = AtomicBool::new(true);
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static MAIN: OnceLock<winit::event_loop::EventLoopProxy<eframe::UserEvent>> = OnceLock::new();
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);
#[cfg(unix)]
static ALERTS: OnceLock<tokio::sync::mpsc::Sender<()>> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);

pub fn wake() {
    let context = CONTEXT.lock().unwrap().clone();
    if let Some(ctx) = context {
        ctx.request_repaint();
    } else if let Some(t) = MAIN.get() {
        let _ = t.send_event(eframe::UserEvent::RequestRepaint {
            viewport_id: egui::ViewportId::ROOT,
            when: std::time::Instant::now(),
            cumulative_pass_nr: 0,
        });
    }
}
fn action(a: u8) {
    ACTION.store(a, SeqCst);
    wake()
}
#[cfg(unix)]
static BADGE: OnceLock<tokio::sync::watch::Sender<u64>> = OnceLock::new();
pub fn refresh_language() {
    #[cfg(windows)]
    win_tray::refresh();
    #[cfg(unix)]
    if let Some(tx) = BADGE.get() {
        tx.send_modify(|_| {});
    }
}
pub fn unread(count: u64) {
    #[cfg(windows)]
    win_tray::unread(count);
    #[cfg(unix)]
    if let Some(tx) = BADGE.get() {
        tx.send_if_modified(|old| {
            let changed = *old != count;
            *old = count;
            changed
        });
    }
}
#[cfg(unix)]
struct Tray(u64);
fn draw_badge(data: &mut image::RgbaImage, n: u64) {
    if n == 0 {
        return;
    }
    let label = if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    };
    const GLYPHS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 2, 7, 2, 0],
    ];
    let width = 16 * label.len() as u32 + 10;
    for y in 0..32u32 {
        for x in 0..width {
            let dx = x.abs_diff(x.clamp(8, width - 9));
            let dy = y.abs_diff(y.clamp(8, 23));
            if dx * dx + dy * dy <= 64 {
                data.put_pixel(64 - width + x, 32 + y, image::Rgba([218, 41, 75, 255]));
            }
        }
    }
    for (i, c) in label.chars().enumerate() {
        let rows = GLYPHS[c.to_digit(10).unwrap_or(10) as usize];
        for y in 0..20 {
            for x in 0..12 {
                if rows[y / 4] & (4 >> (x / 4)) != 0 {
                    data.put_pixel(
                        71 - width + 16 * i as u32 + x,
                        38 + y as u32,
                        image::Rgba([255; 4]),
                    );
                }
            }
        }
    }
}
fn tray_title(count: u64) -> String {
    if count == 0 {
        "TMTX".into()
    } else {
        gettext!("TMTX · Непрочитанные уведомления — {0}", count)
    }
}
fn icon(count: u64) -> image::RgbaImage {
    static ICON: std::sync::LazyLock<image::RgbaImage> = std::sync::LazyLock::new(|| {
        image::load_from_memory(include_bytes!("../icon.png"))
            .unwrap()
            .thumbnail(64, 64)
            .into_rgba8()
    });
    let mut data = ICON.clone();
    draw_badge(&mut data, count);
    data
}

#[test]
fn badge_counts_and_caps() {
    let pixels = icon;
    assert!(pixels(0) != pixels(1) && pixels(9) != pixels(99) && pixels(99) != pixels(100));
    assert!(pixels(100) == pixels(u64::MAX));
    assert!(tray_title(123).contains("123"));
}
#[cfg(unix)]
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "tmtx".into()
    }
    fn title(&self) -> String {
        tray_title(self.0)
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = icon(self.0);
        let (w, h) = data.dimensions();
        for p in data.pixels_mut() {
            p.0.rotate_right(1)
        }
        vec![ksni::Icon {
            width: w as i32,
            height: h as i32,
            data: data.into_raw(),
        }]
    }
    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        action(if HIDDEN.load(SeqCst) { SHOW } else { HIDE })
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [
            (gettext!("Показать TMTX"), SHOW),
            (gettext!("Скрыть в трей"), HIDE),
            (gettext!("Завершить работу"), QUIT),
        ]
        .into_iter()
        .map(|(label, a)| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |_, _| action(a)),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
    fn tray_unavailable(&self, _: ksni::Error) -> bool {
        TRAY_STATE.store(UNAVAILABLE, SeqCst);
        // Hidden::about_to_wait restores the window without overriding a queued Quit.
        wake();
        true
    }
    fn tray_available(&self) {
        TRAY_STATE.store(AVAILABLE, SeqCst);
        wake()
    }
}
pub fn alert() {
    let context = CONTEXT.lock().unwrap().clone();
    if NOTIFY.load(SeqCst)
        && (HIDDEN.load(SeqCst) || context.is_some_and(|c| !c.input(|i| i.focused)))
    {
        #[cfg(windows)]
        win_tray::alert();
        #[cfg(unix)]
        if let Some(tx) = ALERTS.get() {
            let _ = tx.try_send(());
        }
    }
}
#[cfg(unix)]
async fn notify() -> zbus::Result<()> {
    let bus = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &bus,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;
    let hints = std::collections::HashMap::<&str, zbus::wire::OwnedVariant>::new();
    let _: u32 = proxy
        .call(
            "Notify",
            &(
                "TMTX",
                0u32,
                "tmtx",
                "TMTX",
                gettext!("Новое сообщение"),
                Vec::<String>::new(),
                hints,
                crate::dialogs::NOTICE_TIME.as_millis() as i32,
            ),
        )
        .await?;
    Ok(())
}
fn path() -> Option<std::path::PathBuf> {
    appearance::Appearance::path().map(|p| p.with_file_name("desktop"))
}
pub fn settings(ui: &mut egui::Ui, colors: appearance::Colors) {
    let mut n = NOTIFY.load(SeqCst);
    let mut c = CLOSE_TO_TRAY.load(SeqCst);
    let mut changed = settings::switch(ui, &mut n, gettext!("Уведомления в фоне"), colors);
    ui.weak(gettext!("Без текста сообщения на экране."));
    ui.add_space(12.);
    let available = tray_available();
    changed |= ui
        .add_enabled_ui(available, |ui| {
            settings::switch(ui, &mut c, gettext!("При закрытии скрывать в трей"), colors)
        })
        .inner;
    if available && ui.button(gettext!("Скрыть в трей")).clicked() {
        action(HIDE);
    }
    if !available {
        ui.small(gettext!("Трей недоступен. Крестик закроет приложение."));
    } else if c {
        ui.weak(gettext!(
            "Для выхода выберите «Завершить работу» в меню значка."
        ));
    }
    if FAILED.load(SeqCst) {
        ui.small(gettext!("Служба уведомлений недоступна"));
    }
    if changed {
        NOTIFY.store(n, SeqCst);
        CLOSE_TO_TRAY.store(c, SeqCst);
        if let Some(p) = path() {
            let save = || -> std::io::Result<()> {
                let d = p.parent().unwrap();
                std::fs::create_dir_all(d)?;
                let mut f = tempfile::NamedTempFile::new_in(d)?;
                std::io::Write::write_all(&mut f, &[n as u8, c as u8])?;
                f.persist(p)?;
                Ok(())
            };
            if save().is_err() {
                ui.label(gettext!("Ошибка сохранения"));
            }
        }
    }
}
pub fn start(proxy: winit::event_loop::EventLoopProxy<eframe::UserEvent>) {
    MAIN.set(proxy).ok();
    if let Some(p) = path() {
        use std::io::Read;
        let mut b = [0; 2];
        if std::fs::File::open(p)
            .and_then(|mut f| f.read_exact(&mut b))
            .is_ok()
        {
            NOTIFY.store(b[0] == 1, SeqCst);
            CLOSE_TO_TRAY.store(b[1] == 1, SeqCst);
        }
    }
    #[cfg(unix)]
    start_linux();
}

#[cfg(windows)]
pub use win_tray::TrayWindow;

#[cfg(unix)]
fn start_linux() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    ALERTS.set(tx).ok();
    let (sender, mut counts) = tokio::sync::watch::channel(0);
    BADGE.set(sender).ok();
    thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            tokio::spawn(async move {
                // Keep watching when the desktop panel starts after TMTX. With
                // this option spawn can succeed after calling tray_unavailable.
                if let Ok(handle) = Tray(0).assume_sni_available(true).spawn().await {
                    let _ = TRAY_STATE.compare_exchange(STARTING, AVAILABLE, SeqCst, SeqCst);
                    wake();
                    while counts.changed().await.is_ok() {
                        let n = *counts.borrow_and_update();
                        if handle.update(move |t| t.0 = n).await.is_none() {
                            break;
                        }
                    }
                }
                TRAY_STATE.store(UNAVAILABLE, SeqCst);
                wake();
            });
            while rx.recv().await.is_some() {
                let ok = matches!(
                    tokio::time::timeout(std::time::Duration::from_secs(5), notify()).await,
                    Ok(Ok(()))
                );
                FAILED.store(!ok, SeqCst);
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let _ = rx.try_recv();
            }
        })
    });
}

#[derive(Default, Clone, Copy)]
pub struct Geometry {
    pub maximized: bool,
    size: Option<egui::Vec2>,
    origin: Option<egui::Pos2>,
}
impl Geometry {
    fn capture(&mut self, v: &egui::ViewportInfo) {
        if v.minimized == Some(true) {
            return;
        }
        self.maximized = v.maximized.unwrap_or(self.maximized);
        if !self.maximized && v.fullscreen != Some(true) {
            if let Some(rect) = v
                .inner_rect
                .filter(|r| r.width() >= 720. && r.height() >= 480.)
            {
                self.size = Some(rect.size());
            }
            if let Some(rect) = v.outer_rect {
                self.origin = Some(rect.min);
            }
        }
    }
    pub fn builder(self) -> egui::ViewportBuilder {
        let mut b = egui::ViewportBuilder::default()
            .with_inner_size(self.size.unwrap_or(egui::vec2(1000., 700.)))
            .with_maximized(self.maximized);
        if let Some(pos) = self.origin {
            b = b.with_position(pos);
        }
        b
    }
}
pub struct Window {
    pub app: Rc<RefCell<Preview>>,
    pub quitting: bool,
    pub frame_dark: Option<bool>,
    pub maximize: bool,
}
fn window_action(action: u8, close: bool, close_to_tray: bool, available: bool) -> u8 {
    if action == QUIT || (close && !(close_to_tray && available)) {
        QUIT
    } else if close || action == HIDE {
        if available { HIDE } else { 0 }
    } else {
        action
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let a = ACTION.swap(0, SeqCst);
        let mut app = self.app.borrow_mut();
        let close = ctx.input(|i| i.viewport().close_requested());
        if std::mem::take(&mut self.maximize) {
            // Some window managers ignore the initial hint until the surface is mapped.
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        } else {
            ctx.input(|i| {
                let v = i.viewport();
                app.geometry.capture(v);
                // Wayland generally withholds the global origin, even for a normal window.
                if v.inner_rect.is_none()
                    && !app.geometry.maximized
                    && v.minimized != Some(true)
                    && v.fullscreen != Some(true)
                {
                    app.geometry.size = Some(i.screen_rect().size());
                }
            });
        }
        // Closing the native surface for the tray can generate another CloseRequested.
        if HIDDEN.load(SeqCst) && a != QUIT {
            if a == SHOW {
                ACTION.store(SHOW, SeqCst);
            }
            return;
        }
        let a = window_action(a, close, CLOSE_TO_TRAY.load(SeqCst), tray_available());
        if self.quitting || a == QUIT || app.updater.restart_requested() {
            #[cfg(unix)]
            {
                app.voice = None;
            }
            self.quitting = true;
            HIDDEN.store(false, SeqCst);
            if let Some(session) = app.session.as_mut() {
                // Pump compositor events until the worker has flushed the index.
                session.stop();
                if session.finished() {
                    app.session = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                if close {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.centered_and_justified(|ui| ui.label(gettext!("Завершаем работу…")));
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if a == SHOW {
            #[cfg(windows)]
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if a == HIDE {
            #[cfg(unix)]
            {
                app.voice = None;
            }
            HIDDEN.store(true, SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        app.show(ctx);
        if self.frame_dark != Some(app.appearance.dark) {
            self.frame_dark = Some(app.appearance.dark);
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if app.appearance.dark {
                egui::SystemTheme::Dark
            } else {
                egui::SystemTheme::Light
            }));
        }
    }
}
impl Preview {
    pub(super) fn release_graphics(&mut self) {
        #[cfg(unix)]
        {
            self.voice = None;
        }
        self.avatars.release_graphics();
        self.media.release_graphics();
        self.paste.release_graphics();
    }
}

// Destroy the native window while hidden. Wayland cannot unminimize a winit window.
pub fn background(
    app: &mut Preview,
    events: &mut winit::event_loop::EventLoop<eframe::UserEvent>,
) -> eframe::Result<bool> {
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
    CONTEXT.lock().unwrap().take();
    if !HIDDEN.load(SeqCst) {
        return Ok(false);
    }
    app.read_candidate = None;
    app.release_graphics();
    app.settings = false;
    app.login_reveal = false;
    app.reveal = false;
    app.confirm_logout = false;
    app.recovery_open = false;
    app.key_dialog = None;
    app.recovery = Default::default();
    #[cfg(all(unix, target_env = "gnu"))]
    // SAFETY: glibc's thread-safe trim only releases unused heap pages.
    unsafe {
        libc::malloc_trim(0);
    }
    // Keep dispatching compositor events so Wayland destroys the old surface
    // immediately and can process pings while no visible window exists.
    let mut hidden = Hidden { app, quit: false };
    events.set_control_flow(winit::event_loop::ControlFlow::Wait);
    events.run_app_on_demand(&mut hidden)?;
    HIDDEN.store(false, SeqCst);
    Ok(!hidden.quit)
}
struct Hidden<'a> {
    app: &'a mut Preview,
    quit: bool,
}
impl winit::application::ApplicationHandler<eframe::UserEvent> for Hidden<'_> {
    fn resumed(&mut self, _: &winit::event_loop::ActiveEventLoop) {}
    fn window_event(
        &mut self,
        _: &winit::event_loop::ActiveEventLoop,
        _: winit::window::WindowId,
        _: winit::event::WindowEvent,
    ) {
    }
    fn about_to_wait(&mut self, events: &winit::event_loop::ActiveEventLoop) {
        let app = &mut self.app;
        let mut show = false;
        let mut budget = EventBudget::new();
        while let Some(u) = app.session.as_ref().and_then(|s| s.events.try_recv().ok()) {
            show |= matches!(u, Update::End(_) | Update::Verification(_));
            app.apply(u);
            if budget.exhausted() {
                wake();
                break;
            }
        }
        app.request_visible_history();
        let a = ACTION.swap(0, SeqCst);
        self.quit = a == QUIT;
        if self.quit || show || a == SHOW || !tray_available() {
            events.exit();
        }
    }
}
pub fn attach(ctx: &egui::Context) {
    *CONTEXT.lock().unwrap() = Some(ctx.clone());
}

#[test]
fn closing_requires_a_reachable_tray_and_respects_explicit_exit() {
    assert_eq!(window_action(0, true, true, true), HIDE);
    assert_eq!(window_action(0, true, false, true), QUIT);
    assert_eq!(window_action(0, true, true, false), QUIT);
    assert_eq!(window_action(QUIT, true, true, true), QUIT);
    assert_eq!(window_action(QUIT, false, true, true), QUIT);
    assert_eq!(window_action(HIDE, false, false, true), HIDE);
    assert_eq!(window_action(HIDE, false, true, false), 0);
}

#[test]
fn tray_restores_maximized_and_normal_bounds() {
    let mut geometry = Geometry::default();
    let rect = egui::Rect::from_min_size(egui::pos2(45., 95.), egui::vec2(1210., 830.));
    let mut view = egui::ViewportInfo {
        outer_rect: Some(rect),
        inner_rect: Some(rect),
        maximized: Some(false),
        ..Default::default()
    };
    geometry.capture(&view);
    view.maximized = Some(true);
    view.inner_rect = None;
    geometry.capture(&view);
    let b = geometry.builder();
    assert_eq!(b.maximized, Some(true));
    assert_eq!(b.position, Some(rect.min));
    assert_eq!(b.inner_size, Some(rect.size()));
}
