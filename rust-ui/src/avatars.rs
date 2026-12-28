// SPDX-License-Identifier: GPL-3.0-or-later
mod recent;
use super::*;
use matrix_sdk::{
    Client,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{OwnedMxcUri, OwnedUserId, UserId, events::room::MediaSource},
};
use recent::Record;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Member {
    pub joined: bool,
    pub name: String,
    pub photo: Option<OwnedMxcUri>,
}

impl Member {
    pub fn new(name: Option<&str>, photo: Option<&matrix_sdk::ruma::MxcUri>) -> Self {
        Self {
            joined: true,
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
            let mut profile = m
                .as_original()
                .map(|e| {
                    Member::new(
                        e.content.displayname.as_deref(),
                        e.content.avatar_url.as_deref(),
                    )
                })
                .unwrap_or_default();
            profile.joined =
                *m.membership() == matrix_sdk::ruma::events::room::member::MembershipState::Join;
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
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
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

const REFRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(60);
const MAX: usize = 2 * 1024 * 1024;

async fn decode(bytes: Vec<u8>) -> Option<egui::ColorImage> {
    if bytes.len() > MAX {
        return None;
    }
    tokio::task::spawn_blocking(move || crop(&bytes))
        .await
        .ok()?
}

async fn download(client: &Client, request: &MediaRequestParameters) -> Option<egui::ColorImage> {
    let load = async {
        let media = client.media();
        let mut download = media.get_media_content(request, true);
        let mut progress = download.subscribe_to_recv_progress();
        let task = std::future::IntoFuture::into_future(download);
        tokio::pin!(task);
        let bytes = loop {
            tokio::select! {
                Some(p)=progress.next()=>if p.current>MAX||p.total>MAX{return None;},
                result=&mut task=>break result.ok()?,
            }
        };
        decode(bytes).await
    };
    tokio::time::timeout(Duration::from_secs(6), load)
        .await
        .ok()
        .flatten()
}

async fn picture(client: &Client, uri: &OwnedMxcUri, local_only: bool) -> Option<egui::ColorImage> {
    if !uri.is_valid() {
        return None;
    }
    let thumb = MediaFormat::Thumbnail(MediaThumbnailSettings::new(96u32.into(), 96u32.into()));
    let requests = [thumb, MediaFormat::File].map(|format| MediaRequestParameters {
        source: MediaSource::Plain(uri.clone()),
        format,
    });
    let media = client.media();
    // A server without thumbnail support may have supplied only the original.
    // Look for both locally before attempting either network request.
    for request in &requests {
        if let Ok(Some(bytes)) = media.get_cached_media_content(request).await {
            if let Some(image) = decode(bytes).await {
                return Some(image);
            }
            // Avoid retrying a corrupt cached thumbnail indefinitely.
            if !local_only && matches!(request.format, MediaFormat::Thumbnail(_)) {
                let _ = media.remove_media_content(request).await;
            }
        }
    }
    if !local_only {
        for request in &requests {
            if let Some(image) = download(client, request).await {
                return Some(image);
            }
        }
    }
    None
}

pub struct Picture {
    image: Option<egui::ColorImage>,
    refresh_in: Option<Duration>,
}

impl Record {
    async fn cached(&self, client: &Client) -> Option<Picture> {
        let image = match &self.uri {
            Some(uri) => Some(picture(client, uri, true).await?),
            None => None,
        };
        Some(Picture {
            image,
            refresh_in: self.refresh_in(),
        })
    }
}

// None means a transient failure. Only a successful profile without a photo
// is allowed to replace a previously displayed global avatar with initials.
async fn resolve(client: &Client, source: &Source) -> Option<(Record, Picture)> {
    let member = match source {
        Source::Room(uri) => Some(uri),
        Source::User(_, member) => member.as_ref(),
    };
    if let Some(uri) = member
        && let Some(image) = picture(client, uri, false).await
    {
        return Some((
            Record {
                source: source.clone(),
                uri: Some(uri.clone()),
                checked: None,
            },
            Picture {
                image: Some(image),
                refresh_in: None,
            },
        ));
    }
    let Source::User(id, _) = source else {
        return None;
    };
    let profile = tokio::time::timeout(
        Duration::from_secs(6),
        client.account().fetch_user_profile_of(id),
    )
    .await
    .ok()?
    .ok()?;
    let uri = match profile.get("avatar_url") {
        None => None,
        Some(value) if value.is_null() || value.as_str() == Some("") => None,
        Some(value) => Some(OwnedMxcUri::from(value.as_str()?)),
    };
    let image = match &uri {
        Some(uri) if member == Some(uri) => return None,
        Some(uri) => Some(picture(client, uri, false).await?),
        None if member.is_some() => return None,
        None => None,
    };
    Some((
        Record {
            source: source.clone(),
            uri,
            checked: Some(chrono::Utc::now().timestamp()),
        },
        Picture {
            image,
            refresh_in: Some(REFRESH),
        },
    ))
}

async fn fetch(
    client: &Client,
    source: Source,
    previous: Option<Record>,
) -> (Source, Option<Picture>, Option<Record>) {
    if let Some(record) = previous
        && record.refresh_in() != Some(Duration::ZERO)
        && let Some(photo) = record.cached(client).await
    {
        return (source, Some(photo), None);
    }
    match resolve(client, &source).await {
        Some((record, photo)) => (source, Some(photo), Some(record)),
        None => (source, None, None),
    }
}

// Warm up from the saved profile while the first /sync is in flight. Disk
// reads do not share the three network slots with slow profile lookups.
pub async fn serve(
    client: &Client,
    secret: Option<&[u8]>,
    mut requests: tokio::sync::mpsc::Receiver<Source>,
    post: &impl Fn(Update),
) {
    use futures_util::{StreamExt, stream};
    let mut recent = match secret {
        Some(secret) => Some(recent::Recent::open(client, secret).await),
        None => None,
    };
    let mut warm = stream::iter(
        recent
            .as_ref()
            .map(|r| r.entries.clone())
            .unwrap_or_default(),
    )
    .map(|record| async move {
        let photo = record.cached(client).await;
        (record.source, photo)
    })
    .buffer_unordered(3);
    let mut jobs = stream::FuturesUnordered::new();
    loop {
        tokio::select! {
            Some((source, photo)) = warm.next() => {
                if let Some(photo) = photo { post(Update::CachedPicture(source, photo)); }
            }
            request = requests.recv(), if jobs.len() < 3 => {
                let Some(source) = request else { return };
                let previous = recent.as_ref()
                    .and_then(|r| r.entries.iter().find(|e| e.source == source)).cloned();
                jobs.push(fetch(client, source, previous));
            }
            Some((source, photo, record)) = jobs.next(), if !jobs.is_empty() => {
                if let (Some(recent), Some(record)) = (&mut recent, record) {
                    recent.remember(client, record).await;
                }
                post(Update::Picture(source, photo));
            }
        }
    }
}

struct Image {
    pixels: egui::ImageData,
    texture: Option<egui::TextureHandle>,
}

impl Image {
    fn new(image: egui::ColorImage) -> Self {
        Self {
            pixels: image.into(),
            texture: None,
        }
    }
}

#[derive(Default)]
struct Entry {
    image: Option<Image>,
    next: Option<Instant>,
    loading: bool,
    confirmed: bool,
    used: u64,
}

#[derive(Default)]
pub struct Cache {
    items: BTreeMap<Source, Entry>,
    clock: u64,
}

impl Cache {
    pub fn release_graphics(&mut self) {
        for entry in self.items.values_mut() {
            if let Some(image) = &mut entry.image {
                image.texture = None;
            }
        }
    }

    pub fn warm(&mut self, source: Source, photo: Picture) {
        // The first sync can win the race with warmup. Show the cached image
        // while a refresh is pending, but never overwrite a completed result.
        if let Some(entry) = self.items.get_mut(&source) {
            if !entry.confirmed && entry.image.is_none() {
                entry.image = photo.image.map(Image::new);
            }
            return;
        }
        if self.items.len() < 256 {
            self.items.insert(source.clone(), Entry::default());
            self.finish(source, Some(photo));
        }
    }

    pub fn finish(&mut self, source: Source, photo: Option<Picture>) {
        if let Some(entry) = self.items.get_mut(&source) {
            entry.loading = false;
            if let Some(photo) = photo {
                entry.confirmed = true;
                entry.image = photo.image.map(Image::new);
                entry.next = photo.refresh_in.map(|delay| Instant::now() + delay);
            } else {
                entry.next = Some(Instant::now() + RETRY);
            }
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
        let entry = if let Some(entry) = self.items.get_mut(&source) {
            entry
        } else {
            if self.items.len() >= 256 {
                let Some(old) = self
                    .items
                    .iter()
                    .filter(|(_, e)| !e.loading)
                    .min_by_key(|(_, e)| e.used)
                    .map(|(key, _)| key.clone())
                else {
                    return false;
                };
                self.items.remove(&old);
            }
            self.items.entry(source.clone()).or_insert_with(|| Entry {
                next: Some(Instant::now()),
                ..Default::default()
            })
        };
        entry.used = self.clock;
        if !entry.loading
            && let Some(next) = entry.next
            && let Some(session) = session
        {
            let delay = next.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                entry.loading = session.avatars.try_send(source).is_ok();
                if !entry.loading {
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                }
            } else {
                ui.ctx().request_repaint_after(delay);
            }
        }
        let Some(image) = &mut entry.image else {
            return false;
        };
        let texture = image.texture.get_or_insert_with(|| {
            ui.ctx()
                .load_texture("avatar", image.pixels.clone(), egui::TextureOptions::LINEAR)
        });
        egui::Image::new(&*texture)
            .corner_radius(19)
            .paint_at(ui, rect);
        true
    }
}

#[cfg(test)]
mod tests {
    fn loaded(image: egui::ColorImage) -> Option<Picture> {
        Some(Picture {
            image: Some(image),
            refresh_in: None,
        })
    }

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
            from_str(&event.replace("mxc://example.org/a", "mxc://example.org/b")).unwrap(),
        ]);
        room.members.extend(profiles(&batch));
        assert_eq!(
            room.avatar_source(),
            Source::user(user, Some(&"mxc://example.org/b".into()))
        );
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
        cache.finish(uri.clone(), loaded(img));
        frame(&mut cache, true);
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn tray_restores_cached_avatars_on_first_frame_without_network() {
        let (mut session, _) = Session::fixture();
        let (tx, mut requests) = tokio::sync::mpsc::channel(4);
        session.avatars = tx;
        let mut app = Preview::default();
        let user = Source::user("@anna:example.org", None).unwrap();
        let group = Source::Room("mxc://example.org/group".into());
        let frame = |ctx: &egui::Context, app: &mut Preview, ready: [bool; 2]| {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for (n, source) in [&user, &group, &user].into_iter().enumerate() {
                        assert_eq!(
                            app.avatars.paint(
                                ui,
                                egui::pos2(45., 45. + n as f32 * 50.),
                                Some(source.clone()),
                                Some(&session)
                            ),
                            ready[n % 2]
                        );
                    }
                });
            });
            output
                .textures_delta
                .set
                .iter()
                .filter(|(_, delta)| delta.image.size() == [96, 96])
                .count()
        };
        let first = egui::Context::default();
        assert_eq!(frame(&first, &mut app, [false, false]), 0);
        assert_eq!(requests.try_recv().unwrap(), user);
        assert_eq!(requests.try_recv().unwrap(), group);
        let image = crop(include_bytes!("../icon.png")).unwrap();
        app.apply(Update::Picture(user.clone(), loaded(image.clone())));
        assert_eq!(frame(&first, &mut app, [true, false]), 1);
        drop(first);
        app.release_graphics();
        // An in-flight thumbnail can arrive while there is no native window.
        app.apply(Update::Picture(group.clone(), loaded(image)));
        for _ in 0..3 {
            let restored = egui::Context::default();
            assert_eq!(frame(&restored, &mut app, [true, true]), 2);
            assert_eq!(frame(&restored, &mut app, [true, true]), 0);
            assert!(requests.try_recv().is_err());
            drop(restored);
            app.release_graphics();
        }
    }

    #[test]
    fn refresh_keeps_the_texture_until_success_or_confirmed_removal() {
        let user = Source::user("@alice:example.org", None).unwrap();
        let image = egui::ColorImage::filled([96, 96], egui::Color32::RED);
        let mut cache = Cache::default();
        cache.warm(
            user.clone(),
            Picture {
                image: Some(image.clone()),
                refresh_in: Some(Duration::ZERO),
            },
        );
        let (mut session, _) = Session::fixture();
        let (tx, mut requests) = tokio::sync::mpsc::channel(4);
        session.avatars = tx;
        let ctx = egui::Context::default();
        let paint = |cache: &mut Cache, visible| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(
                        cache.paint(ui, egui::pos2(45., 45.), Some(user.clone()), Some(&session)),
                        visible
                    );
                });
            });
        };
        paint(&mut cache, true);
        paint(&mut cache, true);
        assert_eq!(requests.try_recv().unwrap(), user);
        assert!(requests.try_recv().is_err());
        cache.finish(user.clone(), None);
        paint(&mut cache, true);
        assert!(requests.try_recv().is_err());
        cache.items.get_mut(&user).unwrap().next = Some(Instant::now());
        paint(&mut cache, true);
        assert_eq!(requests.try_recv().unwrap(), user);
        cache.finish(
            user.clone(),
            Some(Picture {
                image: None,
                refresh_in: Some(REFRESH),
            }),
        );
        cache.warm(user.clone(), loaded(image).unwrap());
        paint(&mut cache, false);
        assert!(requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn encrypted_index_rejects_another_profile_and_damaged_data() {
        use matrix_sdk::ruma::api::MatrixVersion;
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .homeserver_url("https://example.org")
            .server_versions([MatrixVersion::V1_10])
            .build()
            .await
            .unwrap();
        let mut index = recent::Recent::open(&client, b"first").await;
        let user = Source::user("@alice:example.org", None).unwrap();
        for uri in [Some("mxc://example.org/old".into()), None] {
            index
                .remember(
                    &client,
                    Record {
                        source: user.clone(),
                        uri,
                        checked: Some(1),
                    },
                )
                .await;
        }
        let reopened = recent::Recent::open(&client, b"first").await;
        assert_eq!(reopened.entries.len(), 1);
        assert_eq!(reopened.entries[0].refresh_in(), Some(Duration::ZERO));
        assert!(reopened.entries[0].uri.is_none());
        assert!(
            recent::Recent::open(&client, b"second")
                .await
                .entries
                .is_empty()
        );
        client
            .state_store()
            .set_custom_value_no_read(recent::KEY, vec![1, 2, 3])
            .await
            .unwrap();
        assert!(
            recent::Recent::open(&client, b"first")
                .await
                .entries
                .is_empty()
        );
    }
}
#[cfg(test)]
mod loopback;
