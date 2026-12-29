// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Result, bridge};
use axum::extract::ws::Message;
use matrix_sdk::{
    Room,
    ruma::{
        api::client::voip::get_turn_server_info,
        exports::serde_json::{self, Value, json},
    },
};
use tokio::{
    sync::mpsc,
    time::{Duration, Instant, timeout},
};

pub struct Invite {
    pub id: String,
    pub offer: Value,
    pub party: Option<String>,
    pub expires: Instant,
    pub video: bool,
    pub candidates: Vec<Value>,
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty() && s.len() <= 255)
}
impl Invite {
    pub fn parse(c: &Value, me: &str, age: u64) -> Option<Self> {
        if !c["invitee"].is_null() && c["invitee"] != me {
            return None;
        }
        let party = match &c["version"] {
            v if v == "1" => Some(text(&c["party_id"])?.to_owned()),
            v if v == 0 || v == "0" => None,
            _ => return None,
        };
        let duration = c["lifetime"].as_u64()?.min(120_000).checked_sub(age)?;
        if duration == 0 || c["offer"]["type"] != "offer" {
            return None;
        }
        let sdp = c["offer"]["sdp"].as_str()?;
        if sdp.len() > 64 * 1024 || !sdp.starts_with("v=0") {
            return None;
        }
        Some(Self {
            id: text(&c["call_id"])?.to_owned(),
            offer: c["offer"].clone(),
            party,
            expires: Instant::now() + Duration::from_millis(duration),
            video: sdp
                .lines()
                .any(|line| line.starts_with("m=video ") && !line.starts_with("m=video 0 ")),
            candidates: vec![],
        })
    }
}

async fn send(room: &Room, ty: &str, body: Value) -> Result<()> {
    let err = gettext!("Не удалось отправить сигнал звонка.");
    if !room.encryption_state().is_encrypted() || super::peer(room).await.is_none() {
        return Err(err);
    }
    timeout(Duration::from_secs(10), async {
        room.send_raw(ty, body).await
    })
    .await
    .map_err(|_| err)?
    .map_err(|_| err)?;
    Ok(())
}

pub async fn reject(room: Room, invite: Invite) -> Result<()> {
    if invite.party.is_some() {
        send(
            &room,
            "m.call.reject",
            json!({"call_id":invite.id,"version":"1","party_id":bridge::random()?}),
        )
        .await
    } else {
        send(
            &room,
            "m.call.hangup",
            json!({"call_id":invite.id,"version":0}),
        )
        .await
    }
}

async fn ice(room: &Room) -> Value {
    let request = get_turn_server_info::v3::Request::new();
    if let Ok(Ok(turn)) = timeout(Duration::from_secs(5), async {
        room.client().send(request).await
    })
    .await
    {
        let urls: Vec<_> = turn
            .uris
            .into_iter()
            .filter(|u| u.starts_with("turn:") || u.starts_with("turns:"))
            .collect();
        if !urls.is_empty() {
            return json!([{"urls":urls,"username":turn.username,"credential":turn.password}]);
        }
    }
    json!([])
}

pub struct Call {
    pub id: String,
    pub peer: String,
    pub video: bool,
    pub invite: Option<Invite>,
}

impl Call {
    pub async fn run(self, room: Room, mut events: mpsc::Receiver<Value>) -> Result<()> {
        let party = bridge::random()?;
        let mut info = json!({"call_id":self.id,"version":"1","party_id":party});
        let incoming = self.invite.is_some();
        let mut selected = self.invite.as_ref().and_then(|i| i.party.clone());
        let mut legacy = incoming && selected.is_none();
        if legacy {
            info = json!({"call_id":self.id,"version":0});
        }
        let mut accepted = false;
        let mut sent = false;
        let mut ended = false;
        let mut candidates = self
            .invite
            .as_ref()
            .map(|i| i.candidates.clone())
            .unwrap_or_default();
        let mut deadline = self
            .invite
            .as_ref()
            .map(|v| v.expires)
            .unwrap_or_else(|| Instant::now() + Duration::from_secs(90));
        let result=async {
            let open=async {
                let (s,servers)=tokio::join!(bridge::open(None),ice(&room));
                let (mut socket,_)=s?;
                bridge::write(&mut socket,json!({"classic":true,"video":self.video,"offer":self.invite.as_ref().map(|i|&i.offer),"ice":servers}).to_string()).await?;
                Ok::<_,&'static str>(socket)
            };
            tokio::pin!(open);
            let mut socket:Option<axum::extract::ws::WebSocket>=None;
            let err=gettext!("Не удалось согласовать звонок Classic.");
            loop {
                tokio::select!{
                    _=tokio::time::sleep_until(deadline),if !accepted=>return Err(gettext!("Время ожидания ответа истекло.")),
                    ready=&mut open,if socket.is_none()=>{socket=Some(ready?);}
                    event=events.recv()=>{
                        let Some(event)=event else {return Ok(());};
                        let c=&event["content"];
                        if c["call_id"]!=self.id {continue;}
                        let remote=c["party_id"].as_str();
                        if selected.is_some() && selected.as_deref()!=remote {continue;}
                        match event["type"].as_str(){
                            Some("m.call.answer") if !incoming && sent && !accepted=>{
                                if c["answer"]["type"]!="answer" || !c["answer"]["sdp"].is_string(){continue;}
                                legacy=c["version"]==0 || c["version"]=="0";
                                if !legacy{
                                    let Some(other)=text(&c["party_id"]) else {continue;};
                                    selected=Some(other.to_owned());
                                    let mut choice=info.clone();
                                    choice["selected_party_id"]=json!(other);
                                    send(&room,"m.call.select_answer",choice).await?;
                                }else{info=json!({"call_id":self.id,"version":0});}
                                bridge::write(socket.as_mut().ok_or(err)?,json!({"answer":c["answer"]}).to_string()).await?;
                                accepted=true;
                            }
                            Some("m.call.select_answer") if incoming && !legacy && c["selected_party_id"]!=party=>{
                                ended=true;return Err(gettext!("Звонок принят на другом устройстве."));
                            }
                            Some("m.call.candidates") if candidates.len()<64=>candidates.push(c.clone()),
                            Some("m.call.reject") if !accepted && !incoming && sent=>{
                                ended=true;
                                if let Some(other)=text(&c["party_id"]) {
                                    let mut choice=info.clone();
                                    choice["selected_party_id"]=json!(other);
                                    send(&room,"m.call.select_answer",choice).await?;
                                }
                                return Err(gettext!("Вызов отклонён."));
                            }
                            Some("m.call.hangup")=>{ended=true;return Ok(());}
                            _=>{}
                        }
                    }
                    msg=async{socket.as_mut().unwrap().recv().await},if socket.is_some()=>{
                        let Some(Ok(Message::Text(text)))=msg else{return Ok(());};
                        let v:Value=serde_json::from_str(&text).map_err(|_|err)?;
                        let mut body=info.clone();
                        match v["type"].as_str(){
                            Some("offer") if !incoming && !sent=>{
                                body["offer"]=json!({"type":"offer","sdp":v["sdp"].as_str().ok_or(err)?});
                                body["lifetime"]=json!(60000);
                                body["invitee"]=json!(self.peer);
                                send(&room,"m.call.invite",body).await?;
                                sent=true;
                                deadline=Instant::now()+Duration::from_secs(60);
                            }
                            Some("answer") if incoming && !sent=>{
                                body["answer"]=json!({"type":"answer","sdp":v["sdp"].as_str().ok_or(err)?});
                                send(&room,"m.call.answer",body).await?;
                                sent=true;accepted=true;
                            }
                            Some("ice") if sent=>{
                                let items=v["candidates"].as_array().filter(|v|v.len()<=64).ok_or(err)?;
                                body["candidates"]=json!(items);
                                send(&room,"m.call.candidates",body).await?;
                            }
                            Some("bye")=>return Ok(()),
                            _=>return Err(err),
                        }
                    }
                }
                if accepted {
                    for packet in candidates.drain(..){
                        if (legacy || packet["party_id"].as_str()==selected.as_deref()) && packet["candidates"].is_array(){
                            bridge::write(socket.as_mut().ok_or(err)?,json!({"candidates":packet["candidates"]}).to_string()).await?;
                        }
                    }
                }
            }
        }.await;
        if !ended && (sent || incoming) {
            info["reason"] = json!("user_hangup");
            send(&room, "m.call.hangup", info).await?;
        }
        result
    }
}

#[test]
fn rejects_stale_misdirected_and_incomplete_invites() {
    let mut c = json!({"call_id":"c","version":"1","party_id":"p","lifetime":60000,"invitee":"me","offer":{"type":"offer","sdp":"v=0\r\nm=video 9 RTP/AVP 100\r\n"}});
    assert!(Invite::parse(&c, "me", 59_999).unwrap().video);
    assert!(Invite::parse(&c, "other", 1).is_none());
    assert!(Invite::parse(&c, "me", 60_000).is_none());
    c["party_id"] = Value::Null;
    assert!(Invite::parse(&c, "me", 1).is_none());
    c["version"] = json!(0);
    assert!(Invite::parse(&c, "me", 1).unwrap().party.is_none());
}
