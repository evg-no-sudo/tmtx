// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{appearance::Colors, dialogs, release::*};
use eframe::egui;
use matrix_sdk::{
    reqwest,
    ruma::exports::serde_json::{self, Value},
};
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use std::io::{Seek, Write};
use std::{process::Command, sync::mpsc, time::Duration};

const REPO: &str = "evg-no-sudo/tmtx";
type Candidate = (String, u64);

fn latest(list: &Value, target: &str, current: &str) -> Result<Option<Candidate>, ()> {
    let mut best = version(current).ok_or(())?;
    let mut result = None;
    for release in list.as_array().ok_or(())? {
        if release["draft"] != false {
            continue;
        }
        let Some(v) = release["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix("tmtx-v"))
        else {
            continue;
        };
        let Some(number) = version(v) else { continue };
        if number <= best {
            continue;
        }
        let Some(assets) = release["assets"].as_array() else {
            continue;
        };
        let size = |name: &str| {
            assets
                .iter()
                .find(|f| f["state"] == "uploaded" && f["name"] == name)
                .and_then(|f| f["size"].as_u64())
                .unwrap_or(0)
        };
        let name = filename(target, v);
        let len = size(&name);
        if (1..=LIMIT).contains(&len) && (1..=8192).contains(&size(&format!("{name}.sig"))) {
            best = number;
            result = Some((v.into(), len));
        }
    }
    Ok(result)
}

fn allowed(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "api.github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}
async fn fetch(
    client: &reqwest::Client,
    url: String,
    limit: u64,
    mut progress: impl FnMut(u64),
) -> Result<Vec<u8>, ()> {
    let mut response = client.get(url).send().await.map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let mut data = Vec::new();
    while let Some(bytes) = response.chunk().await.map_err(|_| ())? {
        if data.len() as u64 + bytes.len() as u64 > limit {
            return Err(());
        }
        data.extend_from_slice(&bytes);
        progress(data.len() as u64);
    }
    Ok(data)
}

async fn execute(candidate: Option<Candidate>, report: impl Fn(State)) -> Result<State, ()> {
    let (target, current) = installed().ok_or(())?;
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let client = reqwest::Client::builder()
        .user_agent("TMTX")
        .https_only(true)
        .timeout(Duration::from_secs(90))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 5 && allowed(a.url()) {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .map_err(|_| ())?;
    let Some((v, size)) = candidate else {
        let data = fetch(
            &client,
            format!("https://api.github.com/repos/{REPO}/releases?per_page=50"),
            2 * 1024 * 1024,
            |_| {},
        )
        .await?;
        let releases: Value = serde_json::from_slice(&data).map_err(|_| ())?;
        return Ok(match latest(&releases, &target, &current)? {
            Some(c) => State::Available(c),
            None => State::Current,
        });
    };
    if version(&v).ok_or(())? <= version(&current).ok_or(())? || !(1..=LIMIT).contains(&size) {
        return Err(());
    }
    let url = format!(
        "https://github.com/{REPO}/releases/download/tmtx-v{v}/{}",
        filename(&target, &v)
    );
    let sig = fetch(&client, format!("{url}.sig"), 8192, |_| {}).await?;
    // Avoid queuing a repaint for every network chunk on fast connections.
    let mut last = 0;
    let data = fetch(&client, url, size, |received| {
        if received == size || received - last >= (size / 200).max(1) {
            last = received;
            report(State::Downloading(received, size));
        }
    })
    .await?;
    if data.len() as u64 != size || sig.is_empty() {
        return Err(());
    }
    report(State::Verifying);
    #[cfg(windows)]
    return windows::install(v, &data, &sig, report);
    #[cfg(unix)]
    install(target, v, &data, &sig, report)
}

#[cfg(unix)]
fn install(
    target: String,
    v: String,
    data: &[u8],
    sig: &[u8],
    report: impl Fn(State),
) -> Result<State, ()> {
    let tmp = tempfile::tempdir().map_err(|_| ())?;
    let signature = tmp.path().join("signature");
    let package = tmp.path().join("package");
    std::fs::write(&signature, sig).map_err(|_| ())?;
    std::fs::write(&package, data).map_err(|_| ())?;
    if !verify(&signature, &package) {
        return Ok(State::Invalid);
    }
    let mut bundle = tempfile::tempfile().map_err(|_| ())?;
    bundle
        .write_all(&(sig.len() as u32).to_be_bytes())
        .and_then(|_| bundle.write_all(sig))
        .and_then(|_| bundle.write_all(data))
        .and_then(|_| bundle.rewind())
        .map_err(|_| ())?;
    report(State::Installing);
    let result = Command::new("/usr/bin/pkexec")
        .arg(format!("{DIR}/install"))
        .arg(&v)
        .stdin(bundle)
        .status()
        .map_err(|_| ())?;
    Ok(
        if result.success()
            && installed().is_some_and(|(platform, version)| platform == target && version == v)
        {
            State::Updated(v)
        } else {
            State::Cancelled
        },
    )
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Candidate),
    Downloading(u64, u64),
    Verifying,
    Installing,
    Updated(String),
    RestartFailed,
    Invalid,
    Cancelled,
    Error,
}
#[derive(Default)]
pub struct Updater {
    state: State,
    prompt: bool,
    restart: bool,
    task: Option<mpsc::Receiver<State>>,
    info: Option<Option<(String, String)>>,
}
impl Updater {
    #[cfg(test)]
    pub(super) fn fixture() -> (Self, impl FnOnce()) {
        let (tx, rx) = mpsc::channel();
        tx.send(State::Downloading(5 * 1048576, 8 * 1048576))
            .unwrap();
        let updater = Self {
            task: Some(rx),
            info: Some(Some(("26.04".into(), "0.1.0-31".into()))),
            ..Default::default()
        };
        (updater, move || {
            tx.send(State::Verifying).unwrap();
            tx.send(State::Installing).unwrap();
            tx.send(State::Updated("0.1.0-32".into())).unwrap();
        })
    }

    fn start(&mut self, candidate: Option<Candidate>) {
        self.state = if let Some((_, size)) = &candidate {
            State::Downloading(0, *size)
        } else {
            State::Checking
        };
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        std::thread::spawn(move || {
            let report = |event| {
                if tx.send(event).is_ok() {
                    // The native window may have been recreated from the tray.
                    crate::desktop::wake();
                }
            };
            let state = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| rt.block_on(execute(candidate, &report)).ok())
                .unwrap_or(State::Error);
            report(state);
        });
    }
    pub fn poll(&mut self) {
        if self.info.is_none() {
            self.info = Some(installed());
            if self.info.as_ref().is_some_and(Option::is_some)
                && !std::env::args().any(|a| a == "--demo")
            {
                self.start(None);
            }
        }
        // Drain intermediate progress when the window returns from the tray.
        while let Some(rx) = &self.task {
            match rx.try_recv() {
                Ok(state) => {
                    self.prompt = matches!(state, State::Updated(_));
                    if !matches!(
                        state,
                        State::Downloading(..) | State::Verifying | State::Installing
                    ) {
                        self.task = None;
                    }
                    self.state = state;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.state = State::Error;
                    self.task = None;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }
    pub fn available(&self) -> bool {
        matches!(self.state, State::Available(_) | State::Updated(_))
    }
    pub fn prompt_pending(&self) -> bool {
        self.prompt
    }

    pub fn restart_requested(&self) -> bool {
        self.restart
    }

    #[cfg(windows)]
    pub fn restart_path(&self) -> Option<std::path::PathBuf> {
        match &self.state {
            State::Updated(v) if self.restart => windows_exe(v),
            _ => None,
        }
    }

    pub fn restart_failed(&mut self) {
        self.info = Some(installed());
        self.state = State::RestartFailed;
    }

    pub fn restart_dialog(
        &mut self,
        ctx: &egui::Context,
        c: Colors,
        unsaved: bool,
        temporary: bool,
    ) {
        let State::Updated(version) = &self.state else {
            return;
        };
        let modal = dialogs::sheet(ctx, "restart-update", c).show(ctx, |ui| {
            ui.set_width(386.);
            dialogs::header(ui, 14, gettext!("Обновление установлено"), c);
            ui.label(gettext!(
                "Перезапустить TMTX, чтобы перейти на версию {0}?",
                version
            ));
            if unsaved {
                ui.colored_label(
                    c.warning,
                    gettext!("Несохранённые черновики будут потеряны."),
                );
            }
            if temporary {
                ui.colored_label(
                    c.warning,
                    gettext!("Временный сеанс завершится. Потребуется войти снова."),
                );
            }
            ui.add_space(6.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dialogs::primary(ui, gettext!("Перезапустить"), true, c) {
                    self.restart = true;
                    ctx.request_repaint();
                }
                if ui
                    .add(
                        egui::Button::new(gettext!("Позже"))
                            .frame(false)
                            .min_size(egui::vec2(80., 36.)),
                    )
                    .clicked()
                {
                    ui.close();
                }
            });
        });
        if modal.should_close() || self.restart {
            self.prompt = false;
        }
    }

    pub fn settings(&mut self, ui: &mut egui::Ui, c: Colors) {
        if matches!(self.state, State::RestartFailed) {
            ui.colored_label(
                c.warning,
                gettext!(
                    "Не удалось перезапустить TMTX. Закройте приложение и запустите его снова."
                ),
            );
            return;
        }
        let Some((target, current)) = self.info.as_ref().and_then(Option::as_ref) else {
            ui.label(gettext!(
                "Проверка обновлений доступна в установленном пакете TMTX."
            ));
            return;
        };
        ui.label(gettext!("Версия {0} · {1}", current, target));
        let mut action = None;
        match &self.state {
            State::Checking => busy(ui, c, gettext!("Проверяем GitHub…")),
            State::Downloading(received, total) => {
                let fraction = *received as f32 / *total as f32;
                ui.horizontal(|ui| {
                    ui.strong(gettext!("Загрузка обновления"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(c.accent, format!("{}%", received * 100 / total));
                    });
                });
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_height(7.)
                        .fill(c.accent),
                );
                ui.weak(gettext!(
                    "{0} из {1} МБ",
                    format_args!("{:.1}", *received as f64 / 1048576.),
                    format_args!("{:.1}", *total as f64 / 1048576.)
                ));
            }
            State::Verifying => busy(ui, c, gettext!("Проверяем подпись пакета…")),
            State::Installing => {
                busy(ui, c, gettext!("Устанавливаем обновление…"));
                ui.weak(gettext!(
                    "Если появится системное окно, подтвердите установку."
                ));
            }
            State::Updated(v) => {
                ui.strong(gettext!("Установлена версия {0}", v));
                if dialogs::primary(ui, gettext!("Перезапустить TMTX"), true, c) {
                    self.prompt = true;
                }
            }
            State::Available((v, size)) => {
                if target != "arch" && target != "windows-x64" {
                    ui.small(gettext!("APT автоматически установит необходимые зависимости из системных репозиториев."));
                }
                if ui
                    .button(gettext!(
                        "Скачать и установить {0} ({1} МБ)",
                        v,
                        format_args!("{:.1}", *size as f64 / 1048576.)
                    ))
                    .clicked()
                {
                    action = Some(Some((v.clone(), *size)));
                }
                if ui.button(gettext!("Позже")).clicked() {
                    self.state = State::Idle;
                }
            }
            state => {
                if ui.button(gettext!("Проверить обновления")).clicked() {
                    action = Some(None);
                }
                ui.label(match state {
                    State::Current => gettext!("Новых выпусков нет"),
                    State::Invalid => gettext!("Подпись недействительна. Установка заблокирована."),
                    State::Cancelled => gettext!("Установка отменена или завершилась ошибкой."),
                    State::Error => {
                        gettext!("Ошибка загрузки. Проверьте сеть и повторите попытку.")
                    }
                    _ => "",
                });
            }
        }
        if let Some(candidate) = action {
            self.start(candidate);
        }
    }
}

fn busy(ui: &mut egui::Ui, c: Colors, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Spinner::new().size(16.).color(c.accent));
        ui.label(text);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn updater_does_not_prompt_after_cancel_error_or_disconnection() {
        for outcome in [
            Some(State::Cancelled),
            Some(State::Invalid),
            Some(State::Error),
            None,
        ] {
            let (tx, rx) = mpsc::channel();
            let mut u = Updater {
                info: Some(None),
                task: Some(rx),
                ..Default::default()
            };
            tx.send(State::Verifying).unwrap();
            u.poll();
            assert!(matches!(u.state, State::Verifying) && u.task.is_some());
            if let Some(state) = outcome {
                tx.send(state).unwrap();
            }
            drop(tx);
            u.poll();
            assert!(matches!(
                u.state,
                State::Error | State::Invalid | State::Cancelled
            ));
            assert!(u.task.is_none() && !u.prompt && !u.restart_requested());
        }
    }
    #[test]
    fn only_matching_packages() {
        let release = |v: &str, t: &str| {
            let n = filename(t, v);
            json!({"draft":false,"tag_name":format!("tmtx-v{v}"),"assets":[{"state":"uploaded","size":100,"name":n},{"state":"uploaded","size":120,"name":format!("{n}.sig")}]})
        };
        let mut list = json!([
            release("0.1.0-10", "arch"),
            release("0.1.0-2", "24.04"),
            release("0.1.0-4", "26.04"),
            release("0.1.0-7", "debian12"),
            release("0.1.0-8", "debian13"),
            release("0.1.0-5", "debian10"),
            release("0.1.0-6", "debian11"),
            release("0.1.0-12", "windows-x64")
        ]);
        for (t, v) in [
            ("arch", "0.1.0-10"),
            ("windows-x64", "0.1.0-12"),
            ("24.04", "0.1.0-2"),
            ("26.04", "0.1.0-4"),
            ("debian10", "0.1.0-5"),
            ("debian11", "0.1.0-6"),
            ("debian12", "0.1.0-7"),
            ("debian13", "0.1.0-8"),
        ] {
            assert_eq!(latest(&list, t, "0.1.0-1"), Ok(Some((v.into(), 100))));
            assert_eq!(latest(&list, t, v), Ok(None));
        }
        // Ignore packages from unrelated release channels.
        for other_tag in ["v2.1.0-1", "rust-v2.1.0-1"] {
            let mut other = release("2.1.0-1", "arch");
            other["tag_name"] = json!(other_tag);
            assert_eq!(latest(&json!([other]), "arch", "0.1.0-29"), Ok(None));
        }
        list[0]["assets"][1]["size"] = json!(0);
        list[1]["draft"] = json!(true);
        list[2]["assets"][0]["size"] = json!(LIMIT + 1);
        list[3]["assets"][1]["state"] = json!("new");
        list[4]["assets"][1]["name"] = json!("wrong.sig");
        list[5]["assets"][0]["state"] = json!("new");
        list[6]["assets"][1]["name"] = json!("wrong.sig");
        for t in [
            "arch", "24.04", "26.04", "debian10", "debian11", "debian12", "debian13",
        ] {
            assert_eq!(latest(&list, t, "0.1.0-1"), Ok(None));
        }
    }
    #[test]
    fn redirect_hosts() {
        for u in [
            "http://github.com",
            "https://github.com.evil.test",
            "https://github.com:9090",
            "https://a@github.com",
        ] {
            assert!(!allowed(&url::Url::parse(u).unwrap()));
        }
        assert!(allowed(
            &url::Url::parse("https://release-assets.githubusercontent.com/a").unwrap()
        ));
    }
}
