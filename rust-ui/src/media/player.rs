// SPDX-License-Identifier: GPL-3.0-or-later
mod controls;
mod mpv;
use super::{Gallery, Goal, Id, Key};
use eframe::egui;
use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy)]
struct Status {
    ready: bool,
    position: f64,
    duration: f64,
    paused: bool,
    ended: bool,
    muted: bool,
}

enum Control {
    Toggle,
    Seek(f64),
    Mute,
}

#[derive(Default)]
struct Output {
    status: Status,
    frame: Option<egui::ColorImage>,
}

pub(super) struct Player {
    pub(super) key: Key,
    tx: mpsc::Sender<Control>,
    output: Arc<Mutex<Output>>,
    worker: std::thread::JoinHandle<Result<(), &'static str>>,
    texture: Option<egui::TextureHandle>,
    status: Status,
}

impl Player {
    pub fn start(key: Key, bytes: Vec<u8>, video: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let output = Arc::new(Mutex::new(Output::default()));
        let target = output.clone();
        let worker = std::thread::spawn(move || {
            let decoder = mpv::Decoder::open(&bytes, video)?;
            drop(bytes);
            playback(decoder, video, rx, target)
        });
        Self {
            key,
            tx,
            output,
            worker,
            texture: None,
            status: Status::default(),
        }
    }
}

fn playback(
    mut decoder: mpv::Decoder,
    video: bool,
    rx: mpsc::Receiver<Control>,
    output: Arc<Mutex<Output>>,
) -> Result<(), &'static str> {
    let mut status = Status::default();
    let start = Instant::now();
    loop {
        decoder.loaded(&mut status.ready)?;
        if status.ready {
            status.paused = decoder.flag(c"pause");
            status.ended = decoder.flag(c"eof-reached");
            status.muted = decoder.flag(c"mute");
            if let Some(duration) = decoder.number(c"duration") {
                status.duration = duration.max(0.);
            }
            if let Some(pos) = decoder.number(c"time-pos") {
                status.position = pos.max(0.);
            }
            if status.ended && status.duration > 0. {
                status.position = status.duration;
            }
        } else if start.elapsed() > Duration::from_secs(12) {
            return Err(gettext!("Не удалось начать воспроизведение."));
        }
        let frame = if status.ready && !status.paused {
            decoder.frame()?
        } else {
            None
        };
        // Never hold the mailbox while decoding or waiting on the audio system.
        // Overwrite stale frames if the UI is slow or in the background.
        {
            let mut slot = output.lock().unwrap();
            slot.status = status;
            if frame.is_some() {
                slot.frame = frame;
            }
        }
        let wait = if status.paused {
            100
        } else if video {
            10
        } else {
            40
        };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Ok(Control::Toggle) => {
                if status.ended {
                    decoder.set(c"time-pos", "0")?;
                }
                decoder.set(
                    c"pause",
                    if status.paused || status.ended {
                        "no"
                    } else {
                        "yes"
                    },
                )?;
            }
            Ok(Control::Seek(fraction)) => {
                if status.duration > 0. {
                    decoder.set(
                        c"time-pos",
                        &(status.duration * fraction.clamp(0., 1.)).to_string(),
                    )?;
                }
            }
            Ok(Control::Mute) => decoder.set(c"mute", if status.muted { "no" } else { "yes" })?,
        }
    }
}

impl Gallery {
    // A preview has no Matrix event ID. Never reuse a timeline player's key.
    pub fn preview(&mut self, room: &Id, bytes: &[u8]) {
        if let Some(p) = &self.player
            && p.key.1.is_empty()
        {
            let _ = p.tx.send(Control::Toggle);
        } else {
            self.player = Some(Player::start(
                (room.clone(), String::new()),
                bytes.to_vec(),
                false,
            ));
        }
    }
    pub fn stop_preview(&mut self) {
        if self.player.as_ref().is_some_and(|p| p.key.1.is_empty()) {
            self.player = None;
        }
    }
    pub fn preview_position(&self) -> Option<f32> {
        let p = self.player.as_ref()?;
        (p.key.1.is_empty() && !p.status.ended && !p.status.paused)
            .then(|| (p.status.position / p.status.duration.max(0.01)) as f32)
    }
    pub fn poll_player(
        &mut self,
        ctx: &egui::Context,
        room: Option<&Id>,
        notice: &mut crate::dialogs::Notices,
    ) {
        if let Some(load) = &mut self.request
            && matches!(load.goal, Goal::Play(_))
            && Some(&load.key.0) != room
        {
            load.goal = Goal::Discard;
        }
        let Some(player) = &mut self.player else {
            return;
        };
        if Some(&player.key.0) != room {
            self.player = None;
            return;
        }
        if player.worker.is_finished() {
            let worker = self.player.take().unwrap().worker;
            if let Err(message) = worker
                .join()
                .unwrap_or(Err(gettext!("Воспроизведение остановлено.")))
            {
                notice.error(message);
            }
            return;
        }
        let frame = {
            let mut slot = player.output.lock().unwrap();
            player.status = slot.status;
            slot.frame.take()
        };
        if let Some(frame) = frame {
            if let Some(t) = &mut player.texture {
                t.set(frame, Default::default());
            } else {
                player.texture = Some(ctx.load_texture("matrix-video", frame, Default::default()));
            }
        }
        let delay = if player.status.paused {
            150
        } else if player.texture.is_some() {
            16
        } else {
            60
        };
        ctx.request_repaint_after(Duration::from_millis(delay));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Load;

    #[test]
    fn switching_room_during_download_does_not_start_playback() {
        let id = Id::try_from("!media:example.org").unwrap();
        let other = Id::try_from("!other:example.org").unwrap();
        let mut gallery = Gallery::default();
        gallery.request = Some(Load {
            key: (id.clone(), "$event".to_owned()),
            goal: Goal::Play(true),
            name: "clip.webm".to_owned(),
        });
        gallery.poll_player(
            &egui::Context::default(),
            Some(&other),
            &mut crate::dialogs::Notices::default(),
        );
        gallery.data(id, "$event".into(), vec![1, 2, 3]);
        assert!(gallery.player.is_none() && !gallery.busy());
    }

    #[test]
    fn invalid_file_stops_and_does_not_affect_following_transfers() {
        let id = Id::try_from("!media:example.org").unwrap();
        let mut gallery = Gallery::default();
        let ctx = egui::Context::default();
        let mut notice = crate::dialogs::Notices::default();
        gallery.player = Some(Player::start(
            (id.clone(), "$event".into()),
            b"not an audio stream".to_vec(),
            false,
        ));
        let start = Instant::now();
        while gallery.player.is_some() {
            gallery.poll_player(&ctx, Some(&id), &mut notice);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }
        assert!(notice.has_error("Формат") && !gallery.busy());
    }
}
