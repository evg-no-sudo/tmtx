// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Result, bridge};
use axum::extract::ws::Message;
use matrix_sdk::{
    Room,
    ruma::exports::serde_json::{self, Value, json},
    widget::{
        Capabilities, CapabilitiesProvider, ClientProperties, Filter, Intent,
        MessageLikeEventFilter, StateEventFilter, VirtualElementCallWidgetConfig,
        VirtualElementCallWidgetProperties, WidgetDriver, WidgetSettings,
    },
};
use tokio::time::{Duration, timeout};

pub fn endpoint() -> Result<url::Url> {
    let value = std::env::var("TMTX_ELEMENT_CALL_URL")
        .unwrap_or_else(|_| "https://call.element.io/room/".into());
    url::Url::parse(&value)
        .ok()
        .filter(|u| {
            u.scheme() == "https"
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
        })
        .ok_or(gettext!("Проверьте HTTPS-адрес TMTX_ELEMENT_CALL_URL."))
}

struct Permissions(String);
impl Permissions {
    fn allow(&self, filter: &Filter, send: bool) -> bool {
        match filter {
            Filter::State(StateEventFilter::WithTypeAndStateKey(t, key)) if send => {
                matches!(
                    t.to_string().as_str(),
                    "org.matrix.msc3401.call.member" | "m.call.member"
                ) && (key == &self.0 || key.strip_prefix('_') == Some(self.0.as_str()))
            }
            Filter::State(
                StateEventFilter::WithType(t) | StateEventFilter::WithTypeAndStateKey(t, _),
            ) if !send => matches!(
                t.to_string().as_str(),
                "m.room.create"
                    | "m.room.name"
                    | "m.room.member"
                    | "m.room.encryption"
                    | "io.element.functional_members"
                    | "org.matrix.msc3401.call.member"
                    | "m.call.member"
                    | "org.matrix.msc4143.rtc.slot"
                    | "m.rtc.slot"
            ),
            Filter::MessageLike(MessageLikeEventFilter::WithType(t)) => {
                match t.to_string().as_str() {
                    "org.matrix.msc4075.rtc.notification"
                    | "org.matrix.msc4075.call.notify"
                    | "m.rtc.notification"
                    | "m.call.notify"
                    | "m.rtc.member"
                    | "org.matrix.msc4143.rtc.member"
                    | "io.element.call.reaction"
                    | "m.reaction" => true,
                    "org.matrix.msc4310.rtc.decline" | "m.rtc.decline" => !send,
                    _ => false,
                }
            }
            Filter::ToDevice(t) => matches!(
                t.event_type.to_string().as_str(),
                "io.element.call.encryption_keys" | "m.rtc.encryption_key"
            ),
            _ => false,
        }
    }
}
impl CapabilitiesProvider for Permissions {
    async fn acquire_capabilities(&self, mut c: Capabilities) -> Capabilities {
        c.read.retain(|f| self.allow(f, false));
        c.send.retain(|f| self.allow(f, true));
        c.download_file = false;
        c
    }
}

pub struct Options {
    pub voice: bool,
    pub dark: bool,
    pub answering: bool,
}

pub async fn run(
    room: Room,
    options: Options,
    mut stop: tokio::sync::mpsc::Receiver<Value>,
) -> Result<()> {
    let url = endpoint()?;
    let channel = tokio::select! {
        result=bridge::open(Some(&url))=>result?,
        _=stop.recv()=>return Ok(()),
    };
    widget(room, options, url, channel, stop).await
}

async fn widget(
    room: Room,
    options: Options,
    url: url::Url,
    (mut socket, parent): (axum::extract::ws::WebSocket, String),
    mut stop: tokio::sync::mpsc::Receiver<Value>,
) -> Result<()> {
    let dm = room.direct_targets_length() > 0;
    let intent = match (
        dm,
        options.answering || room.has_active_room_call(),
        options.voice,
    ) {
        (false, false, _) => Intent::StartCall,
        (false, true, _) => Intent::JoinExisting,
        (true, false, true) => Intent::StartCallDmVoice,
        (true, true, true) => Intent::JoinExistingDmVoice,
        (true, false, false) => Intent::StartCallDm,
        (true, true, false) => Intent::JoinExistingDm,
    };
    let id = bridge::random()?;
    let err = gettext!("Не удалось запустить Element Call.");
    let settings = WidgetSettings::new_virtual_element_call_widget(
        VirtualElementCallWidgetProperties {
            widget_id: id.clone(),
            element_call_url: url.to_string(),
            parent_url: Some(parent),
            ..Default::default()
        },
        VirtualElementCallWidgetConfig {
            intent: Some(intent),
            confine_to_room: Some(true),
            app_prompt: Some(false),
            skip_lobby: Some(false),
            ..Default::default()
        },
    )
    .map_err(|_| err)?;
    let props = ClientProperties::new(
        "TMTX",
        "ru".parse().ok(),
        Some(if options.dark { "dark" } else { "light" }.into()),
    );
    let widget = timeout(
        Duration::from_secs(12),
        settings.generate_webview_url(&room, props),
    )
    .await
    .map_err(|_| err)?
    .map_err(|_| err)?;
    let permissions = Permissions(format!(
        "{}_{}_m.call",
        room.own_user_id(),
        room.client().device_id().ok_or(err)?
    ));
    let member = permissions.0.clone();
    let mut delayed = super::leave::DelayedLeave::default();
    let (driver, handle) = WidgetDriver::new(settings);
    let drive = driver.run(room, permissions);
    tokio::pin!(drive);
    bridge::write(
        &mut socket,
        json!({"widget":widget.as_str(),"id":id}).to_string(),
    )
    .await?;
    let mut closing = false;
    let leave = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(leave);
    loop {
        tokio::select! {
            _=&mut leave,if closing=>return Ok(()),
            _=stop.recv(),if !closing=>{
                closing=true;
                leave.as_mut().reset(tokio::time::Instant::now()+Duration::from_secs(3));
                bridge::write(&mut socket,json!({"api":"toWidget","action":"im.vector.hangup","widgetId":id,"requestId":bridge::random()?,"data":{}}).to_string()).await?;
            }
            _=&mut drive=>return Err(err),
            outgoing=handle.recv()=>{
                let message = outgoing.ok_or(err)?;
                if let Some(retry) = delayed.retry(&message).filter(|_| !closing) {
                    if !handle.send(retry) {return Err(err);}
                } else {
                    bridge::write(&mut socket, message).await?;
                }
            },
            incoming=socket.recv()=>{
                match incoming{
                    Some(Ok(Message::Text(text)))=>{
                        let mut v:Value=serde_json::from_str(text.as_str()).map_err(|_|err)?;
                        if v["widgetId"]!=id {continue;}
                        if v["api"]=="fromWidget" && matches!(v["action"].as_str(),Some("io.element.hangup"|"im.vector.hangup"|"io.element.close"|"close")){return Ok(());}
                        let message = delayed.request(&mut v, text.as_str(), &member).unwrap_or_else(||text.to_string());
                        if !handle.send(message){return Err(err);}
                    }
                    Some(Ok(Message::Ping(_)|Message::Pong(_)))=>continue,
                    _=>return Ok(()),
                }
            }
        }
    }
}

#[tokio::test]
async fn widget_cannot_read_chat_or_impersonate_another_member() {
    let requested:Capabilities=serde_json::from_value(json!([
        "org.matrix.msc2762.receive.event:m.room.message",
        "org.matrix.msc2762.send.event:m.room.message",
        "org.matrix.msc2762.send.state_event:org.matrix.msc3401.call.member#_@me:example.org_DEV_m.call",
        "org.matrix.msc2762.send.state_event:org.matrix.msc3401.call.member#_@other:example.org_DEV_m.call",
        "org.matrix.msc2762.receive.state_event:m.room.member",
        "org.matrix.msc4039.download_file","org.matrix.msc4515.rtc_transports"
    ])).unwrap();
    let c = Permissions("@me:example.org_DEV_m.call".into())
        .acquire_capabilities(requested)
        .await;
    assert_eq!(c.send.len(), 1);
    assert_eq!(c.read.len(), 1);
    assert!(!c.download_file && c.rtc_transports);
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use matrix_sdk::{Client, config::SyncSettings, ruma::api::MatrixVersion};
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{Message, client::IntoClientRequest},
    };

    // Real SDK session and widget driver, with no external homeserver or media devices.
    async fn test_room(extra_member: bool) -> Room {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let api=axum::Router::new().fallback(move |uri:axum::http::Uri| async move {
            let body=if uri.path().ends_with("/sync"){
                let mut sync=json!({"next_batch":"next","rooms":{"join":{"!test:example.org":{
                    "state":{"events":[
                        {"type":"m.room.create","sender":"@me:example.org","state_key":"","event_id":"$create","origin_server_ts":123,"content":{"creator":"@me:example.org"}},
                        {"type":"m.room.member","sender":"@me:example.org","state_key":"@me:example.org","event_id":"$member","origin_server_ts":124,"content":{"membership":"join"}},
                        {"type":"m.room.member","sender":"@test:example.org","state_key":"@test:example.org","event_id":"$other","origin_server_ts":125,"content":{"membership":"join"}},
                        {"type":"m.room.encryption","sender":"@me:example.org","state_key":"","event_id":"$enc","origin_server_ts":126,"content":{"algorithm":"m.megolm.v1.aes-sha2"}}
                    ]},"timeline":{"events":[],"limited":false}
                }}},"account_data":{"events":[{"type":"m.direct","content":{"@test:example.org":["!test:example.org"]}}]}});
                if extra_member {
                    sync["rooms"]["join"]["!test:example.org"]["state"]["events"].as_array_mut().unwrap().push(
                        json!({"type":"m.room.member","sender":"@third:example.org","state_key":"@third:example.org","event_id":"$third","origin_server_ts":127,"content":{"membership":"join"}})
                    );
                }
                sync
            }else{json!({})};
            ([("Content-Type","application/json")],body.to_string())
        });
        tokio::spawn(async move {
            let _ = axum::serve(listener, api).await;
        });
        let client = Client::builder()
            .homeserver_url(url)
            .server_versions([MatrixVersion::V1_10])
            .build()
            .await
            .unwrap();
        let session = serde_json::from_value(
            json!({"access_token":"fake-token","user_id":"@me:example.org","device_id":"TEST"}),
        )
        .unwrap();
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .unwrap();
        client.sync_once(SyncSettings::default()).await.unwrap();
        client.joined_rooms().pop().unwrap()
    }

    #[tokio::test]
    #[ignore = "requires loopback sockets"]
    async fn direct_calls_require_exact_members_even_without_summary() {
        let room = test_room(true).await;
        assert!(crate::calls::peer(&room).await.is_none());
        let room = test_room(false).await;
        assert_eq!(room.joined_members_count(), 0);
        let mut manager = crate::calls::Manager::default();
        let ring = json!({"sender":"@test:example.org", "event_id":"$ring",
            "unsigned":{"age":120}, "origin_server_ts":1,
            "content":{"notification_type":"ring","lifetime":90000}});
        assert!(matches!(
            manager
                .event(&room, "org.matrix.msc4075.rtc.notification", ring)
                .await,
            Some(crate::calls::Status::Ring(..))
        ));
    }

    #[tokio::test]
    #[ignore = "requires loopback sockets"]
    async fn local_call_widget_handshake() {
        let room = timeout(Duration::from_secs(12), test_room(false))
            .await
            .unwrap();
        let mut manager = crate::calls::Manager::default();
        let invite = json!({"sender":"@test:example.org","unsigned":{"age":120},"content":{"call_id":"c","party_id":"p","version":"1","lifetime":60000,"offer":{"type":"offer","sdp":"v=0\r\n"}}});
        assert!(matches!(
            manager.event(&room, "m.call.invite", invite).await,
            Some(crate::calls::Status::Incoming(_, _, false))
        ));
        assert!(manager.event(&room,"m.call.hangup",json!({"sender":"@stranger:example.org","content":{"call_id":"c","party_id":"p"}})).await.is_none());
        assert!(matches!(
            manager
                .event(
                    &room,
                    "m.call.hangup",
                    json!({"sender":"@test:example.org","content":{"call_id":"c","party_id":"p"}})
                )
                .await,
            Some(crate::calls::Status::Done(_))
        ));
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (stop, stopped) = tokio::sync::mpsc::channel(1);
        let app = async {
            let url = url::Url::parse("https://call.example.org/room/").unwrap();
            let socket = bridge::listen(Some(&url), move |link| {
                tx.send(link).unwrap();
                Ok(())
            })
            .await
            .unwrap();
            widget(
                room,
                Options {
                    voice: true,
                    dark: true,
                    answering: false,
                },
                url,
                socket,
                stopped,
            )
            .await
            .unwrap();
        };
        let browser = async {
            let link = url::Url::parse(&rx.await.unwrap()).unwrap();
            let origin = link.origin().ascii_serialization();
            let mut request = format!("ws://127.0.0.1:{}/socket", link.port().unwrap())
                .into_client_request()
                .unwrap();
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
            let (mut ws, _) = connect_async(request).await.unwrap();
            ws.send(Message::text(link.fragment().unwrap().to_string()))
                .await
                .unwrap();
            let config = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(!config.contains("fake-token"));
            let c: Value = serde_json::from_str(&config).unwrap();
            let url = url::Url::parse(c["widget"].as_str().unwrap()).unwrap();
            let args = url::form_urlencoded::parse(
                url.fragment().unwrap().trim_start_matches('?').as_bytes(),
            )
            .collect::<std::collections::BTreeMap<_, _>>();
            assert_eq!(args["perParticipantE2EE"], "true");
            assert_eq!(args["parentUrl"], origin);
            assert_eq!(args["roomId"], "!test:example.org");
            assert_eq!(args["intent"], "start_call_dm_voice");
            let loaded = json!({"api":"fromWidget","action":"content_loaded","widgetId":c["id"],"requestId":"loaded","data":{}});
            ws.send(Message::text(loaded.to_string())).await.unwrap();
            loop {
                let mut m: Value =
                    serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap())
                        .unwrap();
                match m["action"].as_str().unwrap() {
                    "content_loaded" => assert!(m["response"].is_object()),
                    "capabilities" => {
                        m["response"] = json!({"capabilities":["org.matrix.msc4515.rtc_transports","org.matrix.msc2762.receive.event:m.room.message"]});
                        ws.send(Message::text(m.to_string())).await.unwrap();
                    }
                    "notify_capabilities" => {
                        assert_eq!(
                            m["data"]["approved"],
                            json!(["org.matrix.msc4515.rtc_transports"])
                        );
                        break;
                    }
                    wrong => panic!("Unexpected widget request {wrong}"),
                }
            }
            drop(stop);
            let stop: Value =
                serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
            assert_eq!(stop["action"], "im.vector.hangup");
        };
        timeout(Duration::from_secs(12), async {
            tokio::join!(app, browser)
        })
        .await
        .unwrap();
    }
}
