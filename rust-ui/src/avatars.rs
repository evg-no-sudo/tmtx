// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::{
    Client,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{OwnedMxcUri, events::room::MediaSource},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Member {
    pub name: String,
    pub photo: Option<OwnedMxcUri>,
}

pub fn profiles(update: &matrix_sdk::sync::JoinedRoomUpdate) -> BTreeMap<String, Member> {
    use matrix_sdk::{
        ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent},
        sync::State,
    };
    let mut profiles = BTreeMap::new();
    let mut record = |event: AnySyncStateEvent| {
        if let AnySyncStateEvent::RoomMember(m) = event {
            let mut profile = Member::default();
            if let Some(e) = m.as_original() {
                profile.name = e
                    .content
                    .displayname
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect();
                profile.photo = e.content.avatar_url.clone().filter(|uri| uri.is_valid());
            }
            profiles.insert(m.state_key().to_string(), profile);
        }
    };
    let (events, before) = match &update.state {
        State::Before(v) => (v, true),
        State::After(v) => (v, false),
    };
    for raw in events {
        if let Ok(event) = raw.deserialize() {
            record(event);
        }
    }
    if before {
        for event in &update.timeline.events {
            let raw = event.raw();
            if raw.get_field::<String>("type").ok().flatten().as_deref() == Some("m.room.member")
                && let Ok(AnySyncTimelineEvent::State(state)) = raw.deserialize()
            {
                record(state);
            }
        }
    }
    profiles
}

impl Room {
    pub fn photo(&self) -> Option<&OwnedMxcUri> {
        self.peer
            .as_ref()
            .and_then(|id| self.members.get(id)?.photo.as_ref())
            .or(self.picture.as_ref())
    }
}

fn crop(bytes: &[u8]) -> Option<egui::ColorImage> {
    let image = crate::media::decode(bytes)?;
    let (w, h) = image.dimensions();
    let side = w.min(h);
    if side == 0 {
        return None;
    }
    let square = image::imageops::crop_imm(&image, (w - side) / 2, (h - side) / 2, side, side);
    let scaled = image::imageops::thumbnail(&*square, 96, 96);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [96, 96],
        scaled.as_raw(),
    ))
}

pub async fn fetch(client: &Client, uri: OwnedMxcUri) -> (OwnedMxcUri, Option<egui::ColorImage>) {
    let load = async {
        let request = MediaRequestParameters {
            source: MediaSource::Plain(uri.clone()),
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(96u32.into(), 96u32.into())),
        };
        let media = client.media();
        let mut download = media.get_media_content(&request, true);
        let mut progress = download.subscribe_to_recv_progress();
        let task = std::future::IntoFuture::into_future(download);
        tokio::pin!(task);
        const MAX: usize = 2 * 1024 * 1024;
        let bytes = loop {
            tokio::select! {
                Some(p)=progress.next()=>if p.current>MAX||p.total>MAX{return None;},
                result=&mut task=>break result.ok()?,
            }
        };
        if bytes.len() > MAX {
            return None;
        }
        tokio::task::spawn_blocking(move || crop(&bytes))
            .await
            .ok()?
    };
    let image = tokio::time::timeout(Duration::from_secs(12), load)
        .await
        .ok()
        .flatten();
    (uri, image)
}

enum Entry {
    Loading,
    Decoded(egui::ColorImage),
    Ready(egui::TextureHandle),
    Retry(Instant),
}

#[derive(Default)]
pub struct Cache {
    items: BTreeMap<OwnedMxcUri, (Entry, u64)>,
    clock: u64,
}

impl Cache {
    pub fn finish(&mut self, uri: OwnedMxcUri, image: Option<egui::ColorImage>) {
        if let Some((state, _)) = self.items.get_mut(&uri) {
            *state = match image {
                Some(image) => Entry::Decoded(image),
                None => Entry::Retry(Instant::now() + Duration::from_secs(60)),
            };
        }
    }

    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        uri: Option<&OwnedMxcUri>,
        session: Option<&Session>,
    ) -> bool {
        let rect = egui::Rect::from_center_size(at, egui::Vec2::splat(38.));
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let Some(uri) = uri.filter(|u| u.is_valid()) else {
            return false;
        };
        self.clock += 1;
        if let Some((entry, used)) = self.items.get_mut(uri) {
            *used = self.clock;
            if matches!(entry, Entry::Decoded(_))
                && let Entry::Decoded(image) = std::mem::replace(entry, Entry::Loading)
            {
                *entry = Entry::Ready(ui.ctx().load_texture(
                    "avatar",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            match entry {
                Entry::Ready(texture) => {
                    egui::Image::new(&*texture)
                        .corner_radius(19)
                        .paint_at(ui, rect);
                    return true;
                }
                Entry::Retry(when) if Instant::now() >= *when => {}
                _ => return false,
            }
        }
        if let Some(s) = session
            && s.avatars.try_send(uri.clone()).is_ok()
        {
            if self.items.len() >= 256
                && let Some(old) = self
                    .items
                    .iter()
                    .filter(|(_, (state, _))| !matches!(state, Entry::Loading))
                    .min_by_key(|(_, (_, used))| *used)
                    .map(|(key, _)| key.clone())
            {
                self.items.remove(&old);
            }
            self.items.insert(uri.clone(), (Entry::Loading, self.clock));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::{
        ruma::exports::serde_json::from_str,
        sync::{JoinedRoomUpdate, State},
    };

    #[test]
    fn member_picture_tracks_sync_and_removal() {
        let mut batch = JoinedRoomUpdate::default();
        let event = r#"{"type":"m.room.member","event_id":"$profile","origin_server_ts":123,"sender":"@a:example.org","state_key":"@a:example.org","content":{"membership":"join","displayname":"Анна","avatar_url":"mxc://example.org/a"}}"#;
        batch.state = State::Before(vec![from_str(event).unwrap()]);
        let mut room = Room {
            members: profiles(&batch),
            peer: Some("@a:example.org".into()),
            ..Default::default()
        };
        assert_eq!(room.display("@a:example.org"), "Анна");
        assert_eq!(room.photo().unwrap().as_str(), "mxc://example.org/a");
        batch.state = State::After(vec![
            from_str(&event.replace("\"mxc://example.org/a\"", "null")).unwrap(),
        ]);
        room.members.extend(profiles(&batch));
        assert!(room.photo().is_none());
        room.picture = Some("mxc://example.org/room".into());
        assert_eq!(room.photo().unwrap().as_str(), "mxc://example.org/room");
    }
    #[test]
    fn thumbnails_reject_invalid_images_and_duplicate_requests() {
        assert!(crop(b"broken").is_none());
        let img = crop(include_bytes!("../icon.png")).unwrap();
        assert_eq!(img.size, [96, 96]);
        let (mut session, _) = Session::fixture();
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        session.avatars = tx;
        let mut cache = Cache::default();
        let uri = "mxc://example.org/a".into();
        let ctx = egui::Context::default();
        let frame = |cache: &mut Cache, ready: bool| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for y in [40., 100.] {
                        assert_eq!(
                            cache.paint(ui, egui::pos2(44., y), Some(&uri), Some(&session)),
                            ready
                        );
                    }
                });
            });
        };
        frame(&mut cache, false);
        assert_eq!(rx.try_recv().unwrap(), uri);
        cache.finish(uri.clone(), Some(img));
        frame(&mut cache, true);
        assert!(rx.try_recv().is_err());
    }
}
