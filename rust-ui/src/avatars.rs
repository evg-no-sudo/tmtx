// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::{
    Client,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{OwnedMxcUri, OwnedUserId, UserId, events::room::MediaSource},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Member {
    pub name: String,
    pub photo: Option<OwnedMxcUri>,
}

impl Member {
    pub fn new(name: Option<&str>, photo: Option<&matrix_sdk::ruma::MxcUri>) -> Self {
        Self {
            name: name
                .unwrap_or_default()
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect(),
            photo: photo.filter(|uri| uri.is_valid()).map(ToOwned::to_owned),
        }
    }
}

pub fn profiles(update: &matrix_sdk::sync::JoinedRoomUpdate) -> BTreeMap<String, Member> {
    use matrix_sdk::{
        ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent},
        sync::State,
    };
    let mut profiles = BTreeMap::new();
    let mut record = |event: AnySyncStateEvent| {
        if let AnySyncStateEvent::RoomMember(m) = event {
            let profile = m
                .as_original()
                .map(|e| {
                    Member::new(
                        e.content.displayname.as_deref(),
                        e.content.avatar_url.as_deref(),
                    )
                })
                .unwrap_or_default();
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

// Keep the room-specific photo in the key: one user can have different
// pictures in different rooms, and membership updates must invalidate it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Room(OwnedMxcUri),
    User(OwnedUserId, Option<OwnedMxcUri>),
}

impl Source {
    pub fn user(id: &str, photo: Option<&OwnedMxcUri>) -> Option<Self> {
        Some(Self::User(UserId::parse(id).ok()?, photo.cloned()))
    }
}

impl Room {
    pub fn avatar_source(&self) -> Option<Source> {
        let peer = self.peer.as_deref().and_then(|id| self.sender_source(id));
        match (&peer, &self.picture) {
            (Some(Source::User(_, Some(_))), _) | (_, None) => peer,
            (_, Some(photo)) => Some(Source::Room(photo.clone())),
        }
    }

    pub fn sender_source(&self, id: &str) -> Option<Source> {
        Source::user(
            id,
            self.members
                .get(id)
                .and_then(|member| member.photo.as_ref()),
        )
    }

    pub fn avatar_label<'a>(&'a self, id: &'a str) -> &'a str {
        if self.peer.as_deref() == Some(id) && !self.title.is_empty() {
            &self.title
        } else {
            self.display(id)
        }
    }
}

fn crop(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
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

async fn download(
    client: &Client,
    uri: &OwnedMxcUri,
    format: MediaFormat,
) -> Option<egui::ColorImage> {
    let load = async {
        let request = MediaRequestParameters {
            source: MediaSource::Plain(uri.clone()),
            format,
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
    tokio::time::timeout(Duration::from_secs(6), load)
        .await
        .ok()
        .flatten()
}

async fn picture(client: &Client, uri: &OwnedMxcUri) -> Option<egui::ColorImage> {
    if !uri.is_valid() {
        return None;
    }
    let thumb = MediaFormat::Thumbnail(MediaThumbnailSettings::new(96u32.into(), 96u32.into()));
    if let Some(image) = download(client, uri, thumb).await {
        return Some(image);
    }
    download(client, uri, MediaFormat::File).await
}

async fn resolve(client: &Client, source: &Source) -> Option<egui::ColorImage> {
    let (id, member) = match source {
        Source::Room(uri) => return picture(client, uri).await,
        Source::User(id, member) => (id, member),
    };
    if let Some(uri) = member
        && let Some(image) = picture(client, uri).await
    {
        return Some(image);
    }
    // A sync delta can omit membership data, especially after resuming.
    let profile = tokio::time::timeout(
        Duration::from_secs(6),
        client.account().fetch_user_profile_of(id),
    )
    .await
    .ok()?
    .ok()?;
    let uri: OwnedMxcUri = profile.get("avatar_url")?.as_str()?.into();
    if member.as_ref() == Some(&uri) {
        return None;
    }
    picture(client, &uri).await
}

pub async fn fetch(client: &Client, source: Source) -> (Source, Option<egui::ColorImage>) {
    let image = resolve(client, &source).await;
    (source, image)
}

enum Entry {
    Loading,
    Decoded(egui::ColorImage),
    Ready(egui::TextureHandle),
    Retry(Instant),
}

#[derive(Default)]
pub struct Cache {
    items: BTreeMap<Source, (Entry, u64)>,
    clock: u64,
}

impl Cache {
    pub fn finish(&mut self, source: Source, image: Option<egui::ColorImage>) {
        if let Some((state, _)) = self.items.get_mut(&source) {
            *state = match image {
                Some(image) => Entry::Decoded(image),
                None => Entry::Retry(Instant::now() + Duration::from_secs(300)),
            };
        }
    }

    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        source: Option<Source>,
        session: Option<&Session>,
    ) -> bool {
        let rect = egui::Rect::from_center_size(at, egui::Vec2::splat(38.));
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let Some(source) = source else {
            return false;
        };
        self.clock += 1;
        if let Some((entry, used)) = self.items.get_mut(&source) {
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
            && s.avatars.try_send(source.clone()).is_ok()
        {
            if self.items.len() >= 256
                && !self.items.contains_key(&source)
                && let Some(old) = self
                    .items
                    .iter()
                    .filter(|(_, (state, _))| !matches!(state, Entry::Loading))
                    .min_by_key(|(_, (_, used))| *used)
                    .map(|(key, _)| key.clone())
            {
                self.items.remove(&old);
            }
            self.items.insert(source, (Entry::Loading, self.clock));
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
        let user = "@a:example.org";
        assert_eq!(
            room.avatar_source(),
            Source::user(user, Some(&"mxc://example.org/a".into()))
        );
        assert_eq!(room.avatar_source(), room.sender_source(user));
        batch.state = State::After(vec![
            from_str(&event.replace("\"mxc://example.org/a\"", "null")).unwrap(),
        ]);
        room.members.extend(profiles(&batch));
        assert_eq!(room.avatar_source(), Source::user(user, None));
        room.members.clear();
        room.title = "Анна".into();
        assert_eq!(room.avatar_label(user), "Анна");
        assert_eq!(room.avatar_source(), room.sender_source(user));
        room.picture = Some("mxc://example.org/room".into());
        assert_eq!(
            room.avatar_source(),
            Some(Source::Room("mxc://example.org/room".into()))
        );
        room.peer = None;
        assert_eq!(
            room.avatar_source(),
            Some(Source::Room("mxc://example.org/room".into()))
        );
    }
    #[test]
    fn animated_avatar_formats_have_a_static_preview() {
        for format in [image::ImageFormat::Gif, image::ImageFormat::WebP] {
            let mut buf = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(16, 20, image::Rgba([255, 0, 0, 255]))
                .write_to(&mut buf, format)
                .unwrap();
            assert_eq!(crop(buf.get_ref()).unwrap().pixels[0], egui::Color32::RED);
        }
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
        let uri = Source::user("@a:example.org", None).unwrap();
        let ctx = egui::Context::default();
        let frame = |cache: &mut Cache, ready: bool| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for y in [40., 100.] {
                        assert_eq!(
                            cache.paint(ui, egui::pos2(44., y), Some(uri.clone()), Some(&session)),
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
    #[tokio::test]
    #[ignore = "requires a loopback socket"]
    async fn local_avatar_download() {
        use matrix_sdk::ruma::api::MatrixVersion;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut steps = Vec::new();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
                let request = lines.next().unwrap();
                let headers = lines
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                let (status, mime, body): (_, _, &[u8]) = if request.contains("/profile/") {
                    assert!(
                        headers
                            .iter()
                            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer fake"))
                    );
                    steps.push("profile");
                    (
                        "200 OK",
                        "application/json",
                        br#"{"avatar_url":"mxc://example.org/a"}"#,
                    )
                } else if request.contains("/thumbnail/example.org/a?") {
                    assert!(request.contains("width=96") && request.contains("height=96"));
                    steps.push("thumbnail");
                    (
                        "404 Not Found",
                        "application/json",
                        br#"{"errcode":"M_NOT_FOUND","error":"missing"}"#,
                    )
                } else if request.contains("/download/example.org/a") {
                    steps.push("file");
                    ("200 OK", "image/png", include_bytes!("../icon.png"))
                } else {
                    (
                        "404 Not Found",
                        "application/json",
                        br#"{"errcode":"M_NOT_FOUND","error":"missing"}"#,
                    )
                };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(body).unwrap();
                if steps.last() == Some(&"file") {
                    break;
                }
            }
            steps
        });
        let client = Client::builder()
            .homeserver_url(format!("http://{addr}"))
            .server_versions([MatrixVersion::V1_10])
            .build()
            .await
            .unwrap();
        let session =
            from_str(r#"{"access_token":"fake","user_id":"@me:example.org","device_id":"TEST"}"#)
                .unwrap();
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .unwrap();
        let (_, image) = fetch(&client, Source::user("@a:example.org", None).unwrap()).await;
        assert_eq!(image.unwrap().size, [96, 96]);
        assert_eq!(server.join().unwrap(), ["profile", "thumbnail", "file"]);
    }
}
