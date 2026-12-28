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
use std::collections::BTreeSet;

pub struct Person {
    pub photo: Option<matrix_sdk::ruma::OwnedMxcUri>,
    pub id: OwnedUserId,
    pub name: String,
}
pub type Results = Result<Vec<Person>, &'static str>;
pub type Started = Result<(Id, String, bool), &'static str>;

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
    Ok((room.room_id().to_owned(), title, direct))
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
