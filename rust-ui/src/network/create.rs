// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::ruma::{
    OwnedUserId,
    api::client::room::{
        Visibility,
        create_room::v3::{CreationContent, Request, RoomPreset},
    },
    events::{
        InitialStateEvent,
        room::{
            encryption::RoomEncryptionEventContent,
            guest_access::{GuestAccess, RoomGuestAccessEventContent},
            history_visibility::{HistoryVisibility, RoomHistoryVisibilityEventContent},
        },
    },
    serde::Raw,
};
use matrix_sdk::ruma::{
    api::client::directory::get_public_rooms_filtered::v3 as directory,
    directory::{PublicRoomsChunk, RoomTypeFilter},
};
use std::collections::BTreeSet;

pub struct Person {
    pub photo: Option<matrix_sdk::ruma::OwnedMxcUri>,
    pub id: OwnedUserId,
    pub name: String,
}
pub type Results = Result<Vec<Person>, &'static str>;
pub enum Opened {
    Chat(Id, String, bool),
    Unencrypted(Id),
}
pub type Started = Result<Opened, &'static str>;

pub struct Listing {
    pub room: PublicRoomsChunk,
    pub joined: bool,
    pub unencrypted: bool,
}
pub type RoomResults = Result<(Vec<Listing>, Option<String>), &'static str>;

fn room_request(query: &str, since: Option<String>) -> directory::Request {
    let mut request = directory::Request::new();
    request.limit = Some(20u32.into());
    request.since = since;
    request.filter.generic_search_term =
        (!query.trim().is_empty()).then(|| query.trim().to_owned());
    request.filter.room_types.push(RoomTypeFilter::Default);
    request
}

pub async fn public_rooms(client: &Client, query: String, since: Option<String>) -> RoomResults {
    let request = room_request(&query, since.clone());
    let response = timeout(
        Duration::from_secs(12),
        client.public_rooms_filtered(request),
    )
    .await
    .map_err(|_| gettext!("Сервер долго не отвечает"))?
    .map_err(|_| {
        gettext!("Не удалось загрузить каталог комнат. Возможно, сервер ограничил доступ.")
    })?;
    let rooms = response
        .chunk
        .into_iter()
        .filter(|r| r.room_type.is_none())
        .map(|room| {
            let joined = client
                .get_room(&room.room_id)
                .filter(|r| r.state() == RoomState::Joined);
            let unencrypted = joined.as_ref().is_some_and(|r| {
                let state = r.encryption_state();
                !state.is_unknown() && !state.is_encrypted()
            });
            Listing {
                room,
                joined: joined.is_some(),
                unencrypted,
            }
        })
        .collect();
    let next = response
        .next_batch
        .filter(|t| !t.is_empty() && Some(t) != since.as_ref());
    Ok((rooms, next))
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum History {
    #[default]
    Joined,
    Invited,
    Shared,
}
#[derive(Clone, Default)]
pub struct Group {
    pub name: String,
    pub topic: String,
    pub alias: String,
    pub public: bool,
    pub listed: bool,
    pub local: bool,
    pub history: History,
    pub invite: BTreeSet<OwnedUserId>,
}

pub enum Start {
    Direct(OwnedUserId),
    Group(Group),
    Public { id: Id, title: String, join: bool },
}

impl Group {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() {
            return Err(gettext!("Укажите название комнаты"));
        }
        let alias = self.alias.trim();
        if !alias.is_empty()
            && !alias
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-=".contains(&b))
        {
            return Err(gettext!(
                "Для адреса используйте латиницу, цифры и символы . _ - ="
            ));
        }
        Ok(())
    }
    fn request(self) -> Result<Request, &'static str> {
        self.validate()?;
        let mut req = Request::new();
        req.name = Some(self.name.trim().into());
        if !self.topic.trim().is_empty() {
            req.topic = Some(self.topic.trim().into());
        }
        if !self.alias.trim().is_empty() {
            req.room_alias_name = Some(self.alias.trim().into());
        }
        req.invite = self.invite.into_iter().collect();
        req.preset = Some(if self.public {
            RoomPreset::PublicChat
        } else {
            RoomPreset::PrivateChat
        });
        req.visibility = if self.public && self.listed {
            Visibility::Public
        } else {
            Visibility::Private
        };
        if self.local {
            let mut cc = CreationContent::new();
            cc.federate = false;
            req.creation_content =
                Some(Raw::new(&cc).map_err(|_| gettext!("Не удалось задать параметры комнаты"))?);
        }
        let history = match self.history {
            History::Joined => HistoryVisibility::Joined,
            History::Invited => HistoryVisibility::Invited,
            History::Shared => HistoryVisibility::Shared,
        };
        req.initial_state = vec![
            InitialStateEvent::with_empty_state_key(
                RoomEncryptionEventContent::with_recommended_defaults(),
            )
            .to_raw_any(),
            InitialStateEvent::with_empty_state_key(RoomHistoryVisibilityEventContent::new(
                history,
            ))
            .to_raw_any(),
            InitialStateEvent::with_empty_state_key(RoomGuestAccessEventContent::new(
                GuestAccess::Forbidden,
            ))
            .to_raw_any(),
        ];
        Ok(req)
    }
}
pub async fn people(client: &Client, q: String) -> Results {
    let response = timeout(Duration::from_secs(10), client.search_users(&q, 20))
        .await
        .map_err(|_| gettext!("Сервер долго не отвечает"))?
        .map_err(|_| gettext!("Каталог недоступен. Введите полный Matrix ID."))?;
    Ok(response
        .results
        .into_iter()
        .filter(|u| Some(u.user_id.as_ref()) != client.user_id())
        .take(20)
        .map(|p| Person {
            photo: p.avatar_url.filter(|uri| uri.is_valid()),
            name: p
                .display_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| p.user_id.localpart().to_owned()),
            id: p.user_id,
        })
        .collect())
}

pub async fn start(client: &Client, request: Start) -> Started {
    let me = client.user_id().ok_or(gettext!("Сеанс недоступен"))?;
    let (room, title, direct) = match request {
        Start::Direct(user) => {
            if user.as_str() == me.as_str() {
                return Err(gettext!("Выберите другого пользователя"));
            }
            let existing = client.get_dm_rooms(&user).find(|r| {
                !r.is_space()
                    && r.encryption_state().is_encrypted()
                    && r.active_members_count() <= 2
            });
            let room = match existing {
                Some(r) => r,
                None => client.create_dm(&user).await.map_err(|_| {
                    gettext!("Не удалось открыть чат. Проверьте Matrix ID и права на приглашение.")
                })?,
            };
            (room, user.to_string(), true)
        }
        Start::Public { id, title, join } => {
            // Always join by the listed ID, never by a potentially reassigned alias.
            let room = match client
                .get_room(&id)
                .filter(|r| r.state() == RoomState::Joined)
            {
                Some(r) => r,
                None if join => client.join_room_by_id(&id).await.map_err(|_| {
                    gettext!("Не удалось вступить в комнату. Проверьте условия доступа.")
                })?,
                None => return Err(gettext!("Вы больше не в комнате. Обновите каталог.")),
            };
            if room.room_id() != id || room.is_space() || room.state() != RoomState::Joined {
                return Err(gettext!("Зашифрованная комната пока недоступна."));
            }
            // publicRooms does not include encryption. The join can finish before sync.
            let state = room.latest_encryption_state().await.map_err(|_| {
                gettext!("Не удалось проверить шифрование комнаты. Повторите попытку.")
            })?;
            if !state.is_unknown() && !state.is_encrypted() {
                return Ok(Opened::Unencrypted(id));
            }
            let direct = room.is_direct().await.unwrap_or(false);
            (room, title, direct)
        }
        Start::Group(g) => {
            if g.local && g.invite.iter().any(|u| u.server_name() != me.server_name()) {
                return Err(gettext!(
                    "В локальную комнату можно пригласить только пользователей своего сервера."
                ));
            }
            let name = g.name.trim().to_owned();
            let room = client.create_room(g.request()?).await.map_err(|_| {
                gettext!("Не удалось создать комнату. Проверьте адрес комнаты и права на сервере.")
            })?;
            (room, name, false)
        }
    };
    if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
        return Err(gettext!("Зашифрованная комната пока недоступна."));
    }
    Ok(Opened::Chat(room.room_id().to_owned(), title, direct))
}

#[test]
fn room_policy_matches_controls_and_never_lists_private_rooms() {
    for (public, listed, visibility, history, expected) in [
        (false, true, Visibility::Private, History::Joined, "joined"),
        (
            true,
            false,
            Visibility::Private,
            History::Invited,
            "invited",
        ),
        (true, true, Visibility::Public, History::Shared, "shared"),
    ] {
        let r = Group {
            name: " Чат ".into(),
            public,
            listed,
            history,
            local: true,
            ..Default::default()
        }
        .request()
        .unwrap();
        assert_eq!(r.visibility, visibility);
        assert!(matches!(
            (public, r.preset),
            (true, Some(RoomPreset::PublicChat)) | (false, Some(RoomPreset::PrivateChat))
        ));
        assert!(!r.creation_content.unwrap().deserialize().unwrap().federate);
        let state = |key: &str| {
            r.initial_state
                .iter()
                .find(|e| e.get_field::<&str>("type").unwrap() == Some(key))
                .unwrap()
                .get_field::<matrix_sdk::ruma::exports::serde_json::Value>("content")
                .unwrap()
                .unwrap()
        };
        assert_eq!(
            state("m.room.encryption")["algorithm"],
            "m.megolm.v1.aes-sha2"
        );
        assert_eq!(
            state("m.room.history_visibility")["history_visibility"],
            expected
        );
        assert_eq!(state("m.room.guest_access")["guest_access"], "forbidden");
    }
}

#[test]
fn public_room_search_stays_on_the_current_homeserver() {
    let first = room_request("  ", None);
    assert!(first.server.is_none() && first.since.is_none());
    assert_eq!(first.filter.generic_search_term, None);
    assert_eq!(first.filter.room_types, [RoomTypeFilter::Default]);
    let page = room_request("  #books:other.example  ", Some("cursor".into()));
    assert!(page.server.is_none());
    assert_eq!(
        page.filter.generic_search_term.as_deref(),
        Some("#books:other.example")
    );
    assert_eq!(page.since.as_deref(), Some("cursor"));
}
