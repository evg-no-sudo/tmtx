// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::search::Worker;
use std::collections::VecDeque;

// Don't persist a false end-of-history checkpoint if a server loops.
// Bound the rolling history independently of the size of the room.
#[derive(Default)]
struct Cursors(VecDeque<String>);

impl Cursors {
    fn advance(&mut self, from: Option<String>, start: &str, next: Option<&str>) -> bool {
        let Some(next) = next else { return true };
        if let Some(from) = from {
            if self.0.len() >= 16 {
                self.0.pop_front();
            }
            self.0.push_back(from);
        }
        next != start && !self.0.iter().any(|token| token == next)
    }
}

// One page per turn. Never open a UI timeline, fetch media or send read markers.
pub(super) async fn run(
    client: &Client,
    index: &Worker,
    queue: &RefCell<Queue>,
    temporary: bool,
    post: &impl Fn(Update),
) {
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
        rooms.push_back((id, from, true, Cursors::default()));
    }
    let mut checked = std::collections::BTreeSet::new();
    let mut pages = 0;
    let mut gaps = false;
    while let Some((id, from, mut contiguous, mut recent)) = rooms.pop_front() {
        if temporary && pages >= 10 {
            post(Update::Backfill(
                true,
                gettext!("Лимит временного сеанса достигнут").into(),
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
        options.limit = 100u32.into();
        options.from = from.clone();
        let Ok(Ok(response)) = timeout(Duration::from_secs(30), room.messages(options)).await
        else {
            gaps = true;
            continue;
        };
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            continue;
        }
        // Old pages can require a session absent from the recent timeline.
        // Retry this page once per room after a successful backup download.
        if response.chunk.iter().any(|e| e.kind.is_utd())
            && !queue.borrow().checked(&id)
            && checked.insert(id.clone())
        {
            let backups = client.encryption().backups();
            if backups.are_enabled().await
                && matches!(
                    timeout(
                        Duration::from_secs(30),
                        backups.download_room_keys_for_room(&id)
                    )
                    .await,
                    Ok(Ok(()))
                )
            {
                queue.borrow_mut().note_backup(&id);
                queue.borrow_mut().mark_room(&id);
                rooms.push_front((id, from, contiguous, recent));
                continue;
            }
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
        let mut next = response.end.filter(|t| !t.is_empty());
        if !recent.advance(from, &response.start, next.as_deref()) {
            gaps = true;
            contiguous = false;
            next = None;
        }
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
            rooms.push_back((id, Some(token), contiguous, recent));
        }
        post(Update::Backfill(
            true,
            gettext!("Обработано страниц — {0}", pages),
        ));
    }
    post(Update::Backfill(
        true,
        if gaps {
            gettext!("Часть истории недоступна. Повторите после восстановления ключей или сети.")
        } else {
            gettext!("Индексация завершена")
        }
        .into(),
    ));
}

#[test]
fn stops_pagination_cycles_without_mixing_rooms() {
    let mut a = Cursors::default();
    assert!(a.advance(None, "0", Some("1")));
    assert!(a.advance(Some("1".into()), "1", Some("2")));
    assert!(!a.advance(Some("2".into()), "2", Some("1")));
    let mut b = Cursors::default();
    assert!(b.advance(Some("2".into()), "2", Some("1")));
    assert!(!b.advance(None, "1", Some("1")));
    assert!(b.advance(Some("1".into()), "1", None));
}
