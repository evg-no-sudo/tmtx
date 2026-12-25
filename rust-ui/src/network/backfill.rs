// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::search::Worker;
use std::collections::VecDeque;

// One page per turn. Never open a UI timeline, fetch media or send read markers.
pub(super) async fn run(client: &Client, index: &Worker, temporary: bool, post: &impl Fn(Update)) {
    let mut rooms = VecDeque::new();
    for room in client.joined_rooms() {
        if room.is_space() || !room.encryption_state().is_encrypted() {
            continue;
        }
        let id = room.room_id().to_owned();
        let from = match index.cursor(&id).await {
            None => return,
            Some(Some(None)) => continue,
            Some(cursor) => cursor.flatten(),
        };
        rooms.push_back((id, from, true));
    }
    let mut pages = 0;
    let mut gaps = false;
    while let Some((id, from, mut contiguous)) = rooms.pop_front() {
        if temporary && pages >= 10 {
            post(Update::Backfill(
                true,
                "Лимит временного сеанса достигнут".into(),
            ));
            return;
        }
        sleep(Duration::from_secs(2)).await;
        let Some(room) = client.get_room(&id) else {
            continue;
        };
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            continue;
        }
        let mut options = matrix_sdk::room::MessagesOptions::backward();
        options.limit = 40u32.into();
        options.from = from.clone();
        let Ok(Ok(response)) = timeout(Duration::from_secs(30), room.messages(options)).await
        else {
            gaps = true;
            continue;
        };
        if room.state() != RoomState::Joined {
            continue;
        }
        let items = RefCell::new(Vec::new());
        for ev in response.chunk {
            if ev.kind.is_utd() {
                contiguous = false;
                gaps = true;
                continue;
            }
            if let Ok(AnySyncTimelineEvent::MessageLike(event)) = ev.raw().deserialize() {
                timeline(&id, event, ev.encryption_info().is_some(), &|u| {
                    if matches!(
                        u,
                        Update::Text(..) | Update::Edited(..) | Update::Removed(..)
                    ) {
                        items.borrow_mut().push(u)
                    }
                });
            }
        }
        let next = response
            .end
            .filter(|t| !t.is_empty() && Some(t) != from.as_ref() && t != &response.start);
        // Retry a gap on a later pass when restored keys may be available.
        if index
            .page(
                id.clone(),
                items.into_inner(),
                contiguous.then(|| next.clone()),
            )
            .await
            .is_none()
        {
            return;
        }
        pages += 1;
        if let Some(token) = next {
            rooms.push_back((id, Some(token), contiguous));
        }
        post(Update::Backfill(
            true,
            format!("Обработано страниц — {pages}"),
        ));
    }
    post(Update::Backfill(
        true,
        if gaps {
            "Часть истории недоступна. Повторите после восстановления ключей или сети."
        } else {
            "Индексация завершена"
        }
        .into(),
    ));
}
