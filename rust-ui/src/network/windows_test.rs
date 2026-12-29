// SPDX-License-Identifier: GPL-3.0-or-later
//! Opt-in integration test. Only use disposable accounts in a dedicated room.
use super::*;
use matrix_sdk::ruma::exports::serde_json;
use std::path::Path;

async fn sync(client: &Client) {
    client
        .sync_once(SyncSettings::default().timeout(Duration::from_millis(300)))
        .await
        .expect("sync");
}

async fn history(client: &Client, id: &Id) -> Vec<Message> {
    sync(client).await;
    sync(client).await;
    let room = encrypted_room(client, id).await.expect("encrypted room");
    let page = room
        .messages(matrix_sdk::room::MessagesOptions::backward())
        .await
        .unwrap();
    let messages = RefCell::new(Vec::new());
    for ev in page.chunk {
        if let Ok(AnySyncTimelineEvent::MessageLike(event)) = ev.raw().deserialize() {
            timeline(id, event, ev.encryption_info().is_some(), &|update| {
                if let Update::Text(_, msg) = update {
                    messages.borrow_mut().push(msg);
                }
            });
        }
    }
    messages.into_inner()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires two disposable Synapse users, an encrypted room and private QA fixtures"]
async fn windows_matrix_pair() {
    let folder = std::env::var_os("TMTX_MATRIX_FIXTURES").expect("test directory");
    let read = |name: &str| std::fs::read(Path::new(&folder).join(name)).expect("fixture");
    let config: serde_json::Value = serde_json::from_slice(&read("qa.json")).unwrap();
    let id = Id::try_from(config["room"].as_str().unwrap()).unwrap();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let http = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .add_root_certificate(reqwest::Certificate::from_pem(&read("ca.crt")).unwrap())
        .identity(reqwest::Identity::from_pem(&read("client.pem")).unwrap())
        .build()
        .unwrap();
    let login = |name: &str| Login {
        mode: Mode::Temporary,
        server: config["server"].as_str().unwrap().into(),
        user: name.into(),
        password: Zeroizing::new(config["password"].as_str().unwrap().into()),
    };
    let a = connect_using(login("alpha"), &mut None, http.clone())
        .await
        .expect("alpha login");
    let b = connect_using(login("beta"), &mut None, http)
        .await
        .expect("beta login");
    for _ in 0..3 {
        tokio::join!(sync(&a), sync(&b));
    }
    let body = Body::draft("**Привет**\n[Matrix](https://matrix.org/)");
    let first = send(&a, &id, &body, None).await.expect("encrypted send");
    let received = history(&b, &id).await;
    let msg = received
        .iter()
        .find(|m| m.id == first)
        .expect("decrypt Markdown");
    assert_eq!(msg.body.editable(), body.editable());
    let reply = send(&b, &id, &"Ответ".into(), Some(&first))
        .await
        .expect("reply");
    assert!(
        history(&a, &id)
            .await
            .iter()
            .any(|m| m.id == reply && m.reply.as_ref() == Some(&first) && *m.body == "Ответ"[..])
    );
    let mut files = Vec::new();
    for (name, mime) in [
        ("report.txt", "text/plain"),
        ("image.png", "image/png"),
        ("sample.ogg", "audio/ogg"),
        ("video.mp4", "video/mp4"),
    ] {
        files.push(Upload {
            name: name.into(),
            mime: mime.parse().unwrap(),
            data: read(name).into(),
            dimensions: (mime == "image/png").then_some((256, 256)),
            voice: None,
        });
    }
    files.push(crate::voice::audio::test_clip());
    let done = std::cell::Cell::new(0);
    upload(&a, &id, &files, None, &done, &|_| {})
        .await
        .expect("upload");
    assert_eq!(done.get(), files.len());
    let received = history(&b, &id).await;
    for (file, kind) in files.iter().zip([
        MediaKind::File,
        MediaKind::Image,
        MediaKind::Audio,
        MediaKind::Video,
        MediaKind::Voice,
    ]) {
        let media = received
            .iter()
            .filter_map(|m| m.media.as_deref())
            .find(|m| m.kind == kind)
            .expect("decrypted media");
        let bytes = jobs::download(&b, media, &|_| {}).await.expect("download");
        assert!(bytes == *file.data, "mismatch for {kind:?}");
    }
    a.logout().await.unwrap();
    b.logout().await.unwrap();
}
