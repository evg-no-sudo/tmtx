// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::ruma::exports::serde_json::from_str;

#[tokio::test]
#[ignore = "requires a loopback socket"]
async fn profile_poll_skips_unchanged_media_and_tracks_replacement_and_removal() {
    use axum::{Router, http::Uri, response::IntoResponse, routing::get};
    use matrix_sdk::ruma::api::MatrixVersion;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let count = Arc::new(AtomicUsize::new(0));
    let sends = count.clone();
    let (out, mut downloads) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().fallback(get(move |uri: Uri| {
        let tx = out.clone();
        let sends = sends.clone();
        async move {
            if uri.path().contains("/profile/") {
                let json = match sends.fetch_add(1, Ordering::Relaxed) {
                    0 | 1 => r#"{"avatar_url":"mxc://example.org/old"}"#,
                    2 => r#"{"avatar_url":"mxc://example.org/new"}"#,
                    _ => "{}",
                };
                ([("content-type", "application/json")], json).into_response()
            } else if uri.path().contains("/thumbnail/") {
                tx.send(uri.path().to_owned()).unwrap();
                (
                    [("content-type", "image/png")],
                    include_bytes!("../../icon.png").as_slice(),
                )
                    .into_response()
            } else {
                axum::http::StatusCode::NOT_FOUND.into_response()
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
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
    let user = Source::user("@alice:example.org", None).unwrap();
    let mut previous = None;
    for (i, expected) in [Some("old"), Some("old"), Some("new"), None]
        .into_iter()
        .enumerate()
    {
        let (_, photo, record) = fetch(&client, user.clone(), previous).await;
        let mut record = record.unwrap();
        assert_eq!(photo.unwrap().image.is_some(), expected.is_some());
        assert_eq!(
            record
                .uri
                .as_ref()
                .map(|u| u.as_str().rsplit('/').next().unwrap()),
            expected
        );
        // A second paint before expiry must not trigger another profile request.
        let (_, cached, change) = fetch(&client, user.clone(), Some(record.clone())).await;
        assert!(change.is_none());
        assert_eq!(cached.unwrap().image.is_some(), expected.is_some());
        assert_eq!(count.load(Ordering::Relaxed), i + 1);
        record.checked = Some(0);
        previous = Some(record);
    }
    assert!(downloads.try_recv().unwrap().ends_with("/old"));
    assert!(downloads.try_recv().unwrap().ends_with("/new"));
    assert!(downloads.try_recv().is_err());
    server.abort();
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
                ("200 OK", "image/png", include_bytes!("../../icon.png"))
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
    let dir = tempfile::tempdir().unwrap();
    let open = || async {
        let client = Client::builder()
            .homeserver_url(format!("http://{addr}"))
            .server_versions([MatrixVersion::V1_10])
            .sqlite_store(dir.path(), Some("test-profile"))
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
        client
    };
    let user = Source::user("@a:example.org", None).unwrap();
    let group = Source::Room("mxc://example.org/a".into());
    let client = open().await;
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let (out, mut events) = tokio::sync::mpsc::unbounded_channel();
    let post = |event| out.send(event).unwrap();
    tx.try_send(user.clone()).unwrap();
    tokio::select! {
        ()=serve(&client,Some(b"test-profile"),rx,&post)=>panic!(),
        ()=async{
            for source in [&user,&group] {
                let Some(Update::Picture(actual,Some(photo)))=events.recv().await else {panic!()};
                assert_eq!(&actual,source);
                assert_eq!(photo.image.unwrap().size,[96,96]);
                if source==&user {tx.try_send(group.clone()).unwrap();}
            }
        }=>(),
        ()=tokio::time::sleep(Duration::from_secs(8))=>panic!("avatar loading timed out"),
    }
    assert_eq!(server.join().unwrap(), ["profile", "thumbnail", "file"]);
    drop(client);

    // A new SDK client and empty UI, with the HTTP server shut down.
    let client = open().await;
    let (_tx, rx) = tokio::sync::mpsc::channel(4);
    let mut app = Preview::default();
    tokio::select! {
        ()=serve(&client,Some(b"test-profile"),rx,&post)=>panic!(),
        ()=async{
            for _ in 0..2 {
                let update=events.recv().await.unwrap();
                assert!(matches!(update,Update::CachedPicture(..)));
                app.apply(update);
            }
        }=>(),
        ()=tokio::time::sleep(Duration::from_secs(3))=>panic!("cache warmup timed out"),
    }
    assert!(app.avatars.items[&group].next.is_none());
    assert!(app.avatars.items[&user].next.unwrap() > Instant::now());
    for key in [&user, &group] {
        assert!(app.avatars.items[key].image.is_some());
    }
}
