// SPDX-License-Identifier: GPL-3.0-or-later
//! One local page, one authenticated browser socket, no Matrix access token.
use super::Result;
use axum::{
    Router,
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse},
    routing::get,
};
use std::time::Duration;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};

pub fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Не удалось создать сеанс звонка.")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn allowed(headers: &HeaderMap, host: &str, origin: &str) -> bool {
    headers.get("host").is_some_and(|v| v == host)
        && headers.get("origin").is_some_and(|v| v == origin)
}

pub async fn open(widget: Option<&url::Url>) -> Result<(WebSocket, String)> {
    listen(widget, |link| {
        let mut browser = std::process::Command::new("/usr/bin/xdg-open")
            .arg(link)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| "Не удалось запустить браузер через xdg-open.")?;
        std::thread::spawn(move || {
            let _ = browser.wait();
        });
        Ok(())
    })
    .await
}

pub(super) async fn listen(
    widget: Option<&url::Url>,
    launch: impl FnOnce(String) -> Result<()>,
) -> Result<(WebSocket, String)> {
    let err = "Не удалось открыть локальное окно звонка.";
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| err)?;
    let host = listener.local_addr().map_err(|_| err)?.to_string();
    let origin = format!("http://{host}");
    let token = random()?;
    let link = format!("{origin}/#{token}");
    let frame = widget
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| "'none'".into());
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; frame-src {frame}; connect-src ws://{host}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let (tx, mut rx) = mpsc::channel(1);
    let local = origin.clone();
    let router = Router::new()
        .route(
            "/",
            get(move || async move {
                (
                    [
                        ("content-security-policy", csp.as_str()),
                        ("referrer-policy", "no-referrer"),
                        ("cache-control", "no-store"),
                    ],
                    Html(include_str!("index.html")),
                )
                    .into_response()
            }),
        )
        .route(
            "/call.js",
            get(|| async {
                (
                    [
                        ("content-type", "text/javascript"),
                        ("cache-control", "no-store"),
                    ],
                    include_str!("call.js"),
                )
            }),
        )
        .route(
            "/socket",
            get(move |headers: HeaderMap, ws: WebSocketUpgrade| async move {
                if !allowed(&headers, &host, &local) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                ws.max_message_size(512 * 1024)
                    .max_frame_size(512 * 1024)
                    .on_upgrade(move |mut socket| async move {
                        if let Ok(Some(Ok(Message::Text(secret)))) =
                            timeout(Duration::from_secs(3), socket.recv()).await
                            && secret.as_str() == token
                        {
                            let _ = tx.try_send(socket);
                        }
                    })
            }),
        );
    // Dropping the server after admission prevents a second tab from joining.
    let server = axum::serve(listener, router);
    launch(link)?;
    tokio::select! {
        _=server=>Err(err),
        res=timeout(Duration::from_secs(45),rx.recv())=>res.ok().flatten().map(|socket|(socket,origin)).ok_or("Браузер не открыл окно звонка."),
    }
}

pub async fn write(socket: &mut WebSocket, text: String) -> Result<()> {
    timeout(
        Duration::from_secs(5),
        socket.send(Message::Text(text.into())),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .ok_or("Окно звонка недоступно.")
}

#[test]
fn rejects_other_origins_and_hosts() {
    let mut headers = HeaderMap::new();
    let host = "127.0.0.1:12345";
    let origin = "http://127.0.0.1:12345";
    headers.insert("host", host.parse().unwrap());
    assert!(!allowed(&headers, host, origin));
    headers.insert("origin", origin.parse().unwrap());
    assert!(allowed(&headers, host, origin));
    assert!(!allowed(&headers, host, "https://other.invalid"));
    assert!(!allowed(&headers, "other.invalid", origin));
}
