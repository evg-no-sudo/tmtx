// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ksni::TrayMethods;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
    },
    thread,
};

const SHOW: u8 = 1;
const HIDE: u8 = 2;
const QUIT: u8 = 3;
static ACTION: AtomicU8 = AtomicU8::new(0);
static AVAILABLE: AtomicBool = AtomicBool::new(false);
static NOTIFY: AtomicBool = AtomicBool::new(true);
static CLOSE: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static MAIN: OnceLock<winit::event_loop::EventLoopProxy<eframe::UserEvent>> = OnceLock::new();
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);
static ALERTS: OnceLock<tokio::sync::mpsc::Sender<()>> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);

pub fn wake() {
    if let Some(ctx) = CONTEXT.lock().unwrap().clone() {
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
struct Tray;
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "tmtx-rust-preview".into()
    }
    fn title(&self) -> String {
        "TMTX".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = image::load_from_memory(include_bytes!("../icon.png"))
            .unwrap()
            .thumbnail(64, 64)
            .into_rgba8();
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
            ("Показать TMTX", SHOW),
            ("Скрыть в трей", HIDE),
            ("Завершить работу", QUIT),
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
        AVAILABLE.store(false, SeqCst);
        action(SHOW);
        true
    }
    fn tray_available(&self) {
        AVAILABLE.store(true, SeqCst);
        wake()
    }
}
pub fn alert() {
    if NOTIFY.load(SeqCst)
        && (HIDDEN.load(SeqCst)
            || CONTEXT
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|c| !c.input(|i| i.focused)))
    {
        if let Some(tx) = ALERTS.get() {
            let _ = tx.try_send(());
        }
    }
}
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
                "tmtx-rust-preview",
                "TMTX",
                "Новое сообщение",
                Vec::<String>::new(),
                hints,
                5000i32,
            ),
        )
        .await?;
    Ok(())
}
fn path() -> Option<std::path::PathBuf> {
    appearance::Appearance::path().map(|p| p.with_file_name("desktop"))
}
pub fn settings(ui: &mut egui::Ui) {
    let mut n = NOTIFY.load(SeqCst);
    let mut c = CLOSE.load(SeqCst);
    let mut changed = ui
        .checkbox(&mut n, "Уведомления в фоне без текста")
        .changed();
    let available = AVAILABLE.load(SeqCst);
    ui.horizontal(|ui| {
        changed |= ui
            .add_enabled(
                available,
                egui::Checkbox::new(&mut c, "При закрытии скрывать в трей"),
            )
            .changed();
        if available && ui.button("Скрыть").clicked() {
            action(HIDE)
        }
    });
    if !available {
        ui.small("Системный трей недоступен");
    }
    if FAILED.load(SeqCst) {
        ui.small("Служба уведомлений недоступна");
    }
    if changed {
        NOTIFY.store(n, SeqCst);
        CLOSE.store(c, SeqCst);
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
                ui.label("Ошибка сохранения");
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
            CLOSE.store(b[1] == 1, SeqCst);
        }
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    ALERTS.set(tx).ok();
    thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            tokio::spawn(async {
                if let Ok(handle) = Tray.spawn().await {
                    AVAILABLE.store(true, SeqCst);
                    wake();
                    let _handle = handle;
                    std::future::pending::<()>().await;
                    AVAILABLE.store(false, SeqCst);
                    action(SHOW);
                }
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

pub struct Window(pub Rc<RefCell<Preview>>);
impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let a = ACTION.swap(0, SeqCst);
        let mut app = self.0.borrow_mut();
        let close = ctx.input(|i| i.viewport().close_requested());
        if a == QUIT {
            HIDDEN.store(false, SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if a == SHOW {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if (a == HIDE || (close && CLOSE.load(SeqCst))) && AVAILABLE.load(SeqCst) {
            HIDDEN.store(true, SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        app.show(ctx);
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
    app.media.release_graphics();
    app.paste.release_graphics();
    app.settings = false;
    app.login_reveal = false;
    app.reveal = false;
    #[cfg(target_env = "gnu")]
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
        while let Some(u) = app.session.as_ref().and_then(|s| s.events.try_recv().ok()) {
            show |= matches!(u, Update::End(_) | Update::Verification(_));
            app.apply(u);
        }
        let a = ACTION.swap(0, SeqCst);
        self.quit = a == QUIT;
        if self.quit || show || a == SHOW || !AVAILABLE.load(SeqCst) {
            events.exit();
        }
    }
}
pub fn attach(ctx: &egui::Context) {
    *CONTEXT.lock().unwrap() = Some(ctx.clone());
}
