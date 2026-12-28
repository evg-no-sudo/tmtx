// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use matrix_sdk::ruma::exports::serde_json;
use rusqlite::{Connection, params};
use std::sync::mpsc::{SyncSender, sync_channel};

pub struct Hit {
    pub room: Id,
    pub event: String,
    pub sender: String,
    pub body: String,
    pub time: String,
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Reply<T> = tokio::sync::oneshot::Sender<T>;
enum Work {
    Enabled(Reply<bool>),
    Enable(bool),
    Cursor(Id, Reply<Option<Option<String>>>),
    Page(Id, Vec<Update>, Option<Option<String>>, Reply<()>),
    Put(Hit, String, u64, bool),
    Remove(Id, String),
    Forget(Id),
    Join(Id),
    Find(u64, String, Vec<Id>),
    Clear,
}
struct Index {
    db: Connection,
    tags: Zeroizing<[u8; 32]>,
    cipher: XChaCha20Poly1305,
    // Reject late pages, edits and key notifications until a fresh join.
    left: std::cell::RefCell<BTreeSet<Id>>,
}
impl Index {
    fn open(db: Connection, secret: &[u8]) -> Result<Self> {
        // A temporary login must not grow an unbounded in-memory SQLite database.
        if db.path().is_none_or(str::is_empty) {
            db.execute_batch("PRAGMA max_page_count=8192;")?;
        }
        db.execute_batch("PRAGMA cache_size=-512; PRAGMA temp_store=MEMORY;
        PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS docs(id INTEGER PRIMARY KEY,room BLOB,target BLOB,event BLOB UNIQUE,author BLOB,ts INTEGER,editable INTEGER,data BLOB);
        CREATE INDEX IF NOT EXISTS by_target ON docs(target,author,ts);
        CREATE INDEX IF NOT EXISTS by_room ON docs(room);
        CREATE TABLE IF NOT EXISTS terms(word BLOB,doc INTEGER REFERENCES docs ON DELETE CASCADE,PRIMARY KEY(word,doc)) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS by_doc ON terms(doc);
        CREATE TABLE IF NOT EXISTS progress(room BLOB PRIMARY KEY,data BLOB);
 CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY,value INTEGER);
 CREATE TABLE IF NOT EXISTS gone(room BLOB,event BLOB PRIMARY KEY);")?;
        let key = Zeroizing::new(blake3::derive_key("TMTX search payload v1", secret));
        Ok(Self {
            db,
            left: Default::default(),
            tags: Zeroizing::new(blake3::derive_key("TMTX search tags v1", secret)),
            cipher: XChaCha20Poly1305::new((&*key).into()),
        })
    }
    fn tag(&self, scope: &str, value: &str) -> [u8; 32] {
        let mut h = blake3::Hasher::new_keyed(&self.tags);
        h.update(scope.as_bytes())
            .update(&[0])
            .update(value.as_bytes());
        *h.finalize().as_bytes()
    }
    fn put(&self, h: Hit, event: &str, ts: u64, editable: bool) -> Result<()> {
        let room = self.tag("room", h.room.as_str());
        let target = self.tag(h.room.as_str(), &h.event);
        let id = self.tag(h.room.as_str(), event);
        if self.db.query_row("SELECT EXISTS(SELECT 1 FROM gone WHERE event IN (?1,?2)) OR EXISTS(SELECT 1 FROM docs WHERE event=?1)",params![id,target],|r|r.get::<_,bool>(0))?{return Ok(())}
        let nonce = random::<24>()?;
        let raw = Zeroizing::new(serde_json::to_vec(&(
            &h.room, &h.event, &h.sender, &h.body, &h.time,
        ))?);
        let mut sealed = nonce.to_vec();
        sealed.extend(
            self.cipher
                .encrypt(
                    (&nonce).into(),
                    Payload {
                        msg: &raw,
                        aad: &id,
                    },
                )
                .map_err(|_| "seal")?,
        );
        let tx = self
            .db
            .is_autocommit()
            .then(|| self.db.unchecked_transaction())
            .transpose()?;
        self.db.execute(
            "INSERT INTO docs(room,target,event,author,ts,editable,data) VALUES(?,?,?,?,?,?,?)",
            params![
                room,
                target,
                id,
                self.tag("author", &h.sender),
                ts,
                editable,
                sealed
            ],
        )?;
        let row = self.db.last_insert_rowid();
        let lower = h.body.to_lowercase();
        let mut stmt = self
            .db
            .prepare_cached("INSERT OR IGNORE INTO terms VALUES(?,?)")?;
        // Long bodies use a common fallback bucket to bound write amplification.
        if lower.chars().take(4097).count() > 4096 {
            stmt.execute(params![&[] as &[u8], row])?;
        } else {
            let boundaries = lower
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(lower.len()));
            for (start, end) in boundaries.clone().zip(boundaries.skip(3)) {
                let word = self.tag("term", &lower[start..end]);
                stmt.execute(params![&word[..16], row])?;
            }
        }
        drop(stmt);
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(())
    }
    fn find(&self, q: &str, rooms: &[Id]) -> Result<Vec<Hit>> {
        let mut hits = vec![];
        let q = q.trim().to_lowercase();
        if q.is_empty() {
            return Ok(hits);
        }
        let allowed: BTreeSet<_> = rooms.iter().map(|r| self.tag("room", r.as_str())).collect();
        let gram = q.chars().take(3).collect::<String>();
        let word = self.tag("term", &gram);
        let mut sql = String::from("SELECT d.room,d.event,d.data FROM docs d ");
        let mut args: Vec<&[u8]> = vec![];
        if gram.chars().count() == 3 {
            sql.push_str("JOIN terms t ON t.doc=d.id AND t.word IN (?,x'') ");
            args.push(&word[..16]);
        }
        sql.push_str("JOIN docs o ON o.event=d.target AND o.target=o.event AND o.author=d.author
        WHERE d.id=CASE WHEN o.editable THEN (SELECT id FROM docs WHERE target=o.event AND author=o.author ORDER BY ts DESC,id DESC LIMIT 1) ELSE o.id END ORDER BY d.id DESC");
        let mut stmt = self.db.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        while let Some(row) = rows.next()? {
            let room: [u8; 32] = row.get(0)?;
            if !allowed.contains(&room) {
                continue;
            }
            let id: [u8; 32] = row.get(1)?;
            let data: Vec<u8> = row.get(2)?;
            let (nonce, body) = data.split_at_checked(24).ok_or("short record")?;
            let plain = Zeroizing::new(
                self.cipher
                    .decrypt(
                        nonce.try_into().map_err(|_| "nonce")?,
                        Payload {
                            msg: body,
                            aad: &id,
                        },
                    )
                    .map_err(|_| "invalid index")?,
            );
            let (r, event, sender, body, time): (Id, String, String, String, String) =
                serde_json::from_slice(&plain)?;
            if self.tag("room", r.as_str()) == room && body.to_lowercase().contains(&q) {
                hits.push(Hit {
                    room: r,
                    event,
                    sender,
                    body,
                    time,
                });
                if hits.len() == 100 {
                    break;
                }
            }
        }
        Ok(hits)
    }
    // A missing row starts at the newest page. Encrypted JSON null means finished.
    fn cursor(&self, r: &Id) -> Result<Option<Option<String>>> {
        use rusqlite::OptionalExtension;
        let data: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT data FROM progress WHERE room=?",
                [self.tag("room", r.as_str())],
                |row| row.get(0),
            )
            .optional()?;
        let Some(data) = data else { return Ok(None) };
        let (nonce, body) = data.split_at_checked(24).ok_or("short cursor")?;
        let raw = Zeroizing::new(
            self.cipher
                .decrypt(
                    nonce.try_into().map_err(|_| "nonce")?,
                    Payload {
                        msg: body,
                        aad: &self.tag("progress", r.as_str()),
                    },
                )
                .map_err(|_| "cursor")?,
        );
        Ok(Some(serde_json::from_slice(&raw)?))
    }
    fn checkpoint(&self, r: &Id, next: Option<String>) -> Result<()> {
        let raw = Zeroizing::new(serde_json::to_vec(&next)?);
        let nonce = random::<24>()?;
        let mut data = nonce.to_vec();
        data.extend(
            self.cipher
                .encrypt(
                    (&nonce).into(),
                    Payload {
                        msg: &raw,
                        aad: &self.tag("progress", r.as_str()),
                    },
                )
                .map_err(|_| "cursor")?,
        );
        self.db.execute(
            "INSERT OR REPLACE INTO progress VALUES(?,?)",
            params![self.tag("room", r.as_str()), data],
        )?;
        Ok(())
    }
    fn apply(&self, w: Work) -> Result<Option<Update>> {
        match &w {
            Work::Put(h, ..) if self.left.borrow().contains(&h.room) => return Ok(None),
            Work::Remove(r, _) if self.left.borrow().contains(r) => return Ok(None),
            _ => {}
        }
        match w {
            Work::Join(r) => {
                self.left.borrow_mut().remove(&r);
            }
            Work::Enabled(reply) => {
                let _ = reply.send(self.db.query_row(
                    "SELECT COALESCE((SELECT value FROM preferences WHERE key='auto'),1)",
                    [],
                    |row| row.get(0),
                )?);
            }
            Work::Enable(on) => {
                self.db
                    .execute("INSERT OR REPLACE INTO preferences VALUES('auto',?)", [on])?;
            }
            Work::Cursor(r, reply) => {
                let _ = reply.send(self.cursor(&r)?);
            }
            Work::Page(r, items, next, reply) => {
                if self.left.borrow().contains(&r) {
                    let _ = reply.send(());
                    return Ok(None);
                }
                let tx = self.db.unchecked_transaction()?;
                for u in &items {
                    if let Some(work) = Worker::document(u) {
                        self.apply(work)?;
                    }
                }
                if let Some(token) = next {
                    self.checkpoint(&r, token)?;
                }
                tx.commit()?;
                let _ = reply.send(());
            }
            Work::Put(h, e, t, editable) => self.put(h, &e, t, editable)?,
            Work::Clear => {
                self.db.execute_batch(
                    "BEGIN; DELETE FROM progress; DELETE FROM docs; COMMIT; VACUUM;",
                )?;
                return Ok(Some(Update::Notice(gettext!("Поисковый индекс очищен"))));
            }
            Work::Forget(r) => {
                let room = self.tag("room", r.as_str());
                let tx = self.db.unchecked_transaction()?;
                self.db.execute("DELETE FROM docs WHERE room=?", [room])?;
                self.db.execute("DELETE FROM gone WHERE room=?", [room])?;
                self.db
                    .execute("DELETE FROM progress WHERE room=?", [room])?;
                tx.commit()?;
                self.left.borrow_mut().insert(r);
            }
            Work::Remove(r, e) => {
                let id = self.tag(r.as_str(), &e);
                let tx = self
                    .db
                    .is_autocommit()
                    .then(|| self.db.unchecked_transaction())
                    .transpose()?;
                self.db.execute(
                    "INSERT OR IGNORE INTO gone VALUES(?,?)",
                    params![self.tag("room", r.as_str()), id],
                )?;
                self.db
                    .execute("DELETE FROM docs WHERE event=?1 OR target=?1", [id])?;
                if let Some(tx) = tx {
                    tx.commit()?;
                }
            }
            Work::Find(n, q, rooms) => return Ok(Some(Update::Hits(n, self.find(&q, &rooms)?))),
        }
        Ok(None)
    }
}
pub struct Worker(
    Option<SyncSender<Work>>,
    Option<std::thread::JoinHandle<()>>,
);
impl Drop for Worker {
    fn drop(&mut self) {
        self.0.take();
        if let Some(h) = self.1.take() {
            let _ = h.join();
        }
    }
}
impl Worker {
    pub fn new(
        p: Option<&profile::Profile>,
        out: tokio::sync::mpsc::UnboundedSender<Update>,
    ) -> Self {
        let profile = p.map(|p| (p.db.join("search-v1.sqlite"), p.key.clone()));
        let (tx, rx) = sync_channel(128);
        let task = std::thread::spawn(move || {
            let run = || -> Result<()> {
                let idx = if let Some((path, key)) = profile {
                    Index::open(Connection::open(path)?, key.as_bytes())?
                } else {
                    Index::open(Connection::open_in_memory()?, &random::<32>()?)?
                };
                // Batch successive documents without crossing search, checkpoint or clear commands.
                let mut pending = None;
                while let Some(w) = pending.take().or_else(|| rx.recv().ok()) {
                    if matches!(w, Work::Put(..) | Work::Remove(..)) {
                        let tx = idx.db.unchecked_transaction()?;
                        idx.apply(w)?;
                        for _ in 1..100 {
                            match rx.try_recv() {
                                Ok(item @ (Work::Put(..) | Work::Remove(..))) => {
                                    idx.apply(item)?;
                                }
                                other => {
                                    pending = other.ok();
                                    break;
                                }
                            }
                        }
                        tx.commit()?;
                        continue;
                    }
                    if let Some(u) = idx.apply(w)? {
                        if out.send(u).is_err() {
                            break;
                        }
                    }
                }
                Ok(())
            };
            if run().is_err() {
                let _ = out.send(Update::IndexFailed);
            }
        });
        Self(Some(tx), Some(task))
    }
    fn send(&self, w: Work) {
        let _ = self.0.as_ref().unwrap().send(w);
    }
    pub fn clear(&self) {
        self.send(Work::Clear)
    }
    pub fn find(&self, n: u64, q: String, rooms: Vec<Id>) {
        self.send(Work::Find(n, q, rooms))
    }
    pub fn enable(&self, on: bool) {
        self.send(Work::Enable(on));
    }
    async fn ask<T>(&self, f: impl FnOnce(Reply<T>) -> Work) -> Option<T> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(f(tx));
        rx.await.ok()
    }
    pub async fn enabled(&self) -> bool {
        self.ask(Work::Enabled).await.unwrap_or(false)
    }
    pub async fn cursor(&self, r: &Id) -> Option<Option<Option<String>>> {
        self.ask(|tx| Work::Cursor(r.clone(), tx)).await
    }
    pub async fn page(
        &self,
        r: Id,
        items: Vec<Update>,
        next: Option<Option<String>>,
    ) -> Option<()> {
        self.ask(|tx| Work::Page(r, items, next, tx)).await
    }
    fn document(u: &Update) -> Option<Work> {
        match u {
            Update::Text(r, m) => Some(Work::Put(
                Hit {
                    room: r.clone(),
                    event: m.id.clone(),
                    body: m.body.to_string(),
                    sender: m.sender.clone(),
                    time: m.time.clone(),
                },
                m.id.clone(),
                0,
                m.media.is_none(),
            )),
            Update::Edited(r, target, id, who, text, ts) => Some(Work::Put(
                Hit {
                    room: r.clone(),
                    event: target.clone(),
                    body: text.to_string(),
                    sender: who.clone(),
                    time: String::new(),
                },
                id.clone(),
                *ts,
                false,
            )),
            Update::Removed(r, e) => Some(Work::Remove(r.clone(), e.clone())),
            Update::Left(r) => Some(Work::Forget(r.clone())),
            Update::Room(r, _) => Some(Work::Join(r.clone())),
            _ => None,
        }
    }
    pub fn observe(&self, u: &Update) {
        if let Some(w) = Self::document(u) {
            self.send(w);
            return;
        }
        match u {
            Update::History(_, _, _, items) | Update::Refill(_, _, items) => {
                for item in items {
                    self.observe(item)
                }
            }
            Update::Resolved(_, _, Some(u)) => self.observe(u),
            _ => (),
        }
    }
}

#[derive(Default)]
pub struct Search {
    last: Option<(String, Vec<Id>)>,
    serial: u64,
    hits: Vec<Hit>,
    failed: bool,
    pending: bool,
    ready: bool,
    due: Option<std::time::Instant>,
}
impl Search {
    pub fn dismiss(&mut self) {
        if self.last.is_some() {
            self.invalidate();
        }
    }
    // Keep the last complete page until its replacement arrives. Coalesce
    // invalidations without postponing the deadline on a busy sync stream.
    pub fn refresh(&mut self) {
        if self.last.is_some() && self.due.is_none() {
            self.due = Some(std::time::Instant::now() + std::time::Duration::from_millis(220));
        }
    }
    pub fn observe(&mut self, update: &Update) {
        if self.last.is_none() {
            return;
        }
        match update {
            Update::History(_, _, _, items) | Update::Refill(_, _, items) => {
                for item in items {
                    self.observe(item);
                }
            }
            Update::Resolved(_, _, Some(item)) => self.observe(item),
            Update::Removed(room, event) | Update::Edited(room, event, ..) => {
                // A reply already in flight may still contain the original body.
                self.hits
                    .retain(|hit| &hit.room != room || &hit.event != event);
                if self.pending {
                    self.serial += 1;
                    self.pending = false;
                }
                self.refresh();
            }
            Update::Left(room) => {
                self.hits.retain(|h| &h.room != room);
                if self.pending {
                    self.serial += 1;
                    self.pending = false;
                }
                self.refresh();
            }
            Update::Text(..) | Update::Backfill(..) => self.refresh(),
            _ => {}
        }
    }
    pub fn invalidate(&mut self) {
        self.ready = false;
        self.due = None;
        self.last = None;
        self.serial += 1;
        self.hits = Vec::new();
        self.pending = false;
    }
    pub fn failed(&mut self) {
        self.invalidate();
        self.failed = true;
    }
    pub fn results(&mut self, n: u64, h: Vec<Hit>) {
        if n == self.serial && self.pending {
            self.ready = true;
            self.hits = h;
            self.pending = false
        }
    }
}
impl Preview {
    pub fn search_panel(&mut self, ui: &mut egui::Ui, color: egui::Color32) {
        let s = &mut self.search;
        if self.session.is_none() || s.failed {
            if s.failed {
                ui.label(gettext!("Индекс недоступен. Поиск по открытым сообщениям."));
            }
            let hits = self.matches();
            if hits.is_empty() {
                ui.label(gettext!("Совпадений нет"));
            }
            for (i, j) in hits {
                ui.colored_label(color, &self.rooms[i].title);
                if ui
                    .link(self.rooms[i].body(&self.rooms[i].visible()[j]))
                    .clicked()
                {
                    self.current = Some(i);
                    self.query.clear();
                    ui.memory_mut(|m| m.data.insert_temp("jump".into(), j));
                    break;
                }
            }
            return;
        }
        let rooms = self
            .rooms
            .iter()
            .enumerate()
            .filter(|(i, r)| self.nav.includes(r) && (self.global || Some(*i) == self.current))
            .filter_map(|(_, r)| r.id.clone())
            .collect::<Vec<_>>();
        let key = (self.query.trim().to_lowercase(), rooms);
        if s.last.as_ref() != Some(&key) {
            // Keep only matches that are still valid while refining a query.
            let mut retained = std::mem::take(&mut s.hits);
            retained.retain(|h| key.1.contains(&h.room) && h.body.to_lowercase().contains(&key.0));
            s.invalidate();
            s.hits = retained;
            s.last = Some(key.clone());
            s.refresh();
        }
        if !s.pending
            && let Some(t) = s.due
        {
            if t > std::time::Instant::now() {
                ui.ctx()
                    .request_repaint_after(t.saturating_duration_since(std::time::Instant::now()));
            } else if self.session.as_ref().unwrap().request(Command::Find(
                s.serial + 1,
                key.0,
                key.1,
            )) {
                s.serial += 1;
                s.due = None;
                s.pending = true;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if s.hits.is_empty() {
            ui.label(if s.ready {
                gettext!("Совпадений нет")
            } else {
                gettext!("Поиск…")
            });
            return;
        }
        if s.hits.len() == 100 {
            ui.label(gettext!("Первые 100 результатов"));
        }
        for h in &s.hits {
            let Some(i) = self
                .rooms
                .iter()
                .position(|r| r.id.as_ref() == Some(&h.room))
            else {
                continue;
            };
            let r = &self.rooms[i];
            ui.colored_label(color, &r.title);
            ui.small(format!("{} {}", h.sender, h.time));
            if let Some(j) = r.visible().iter().position(|m| m.id == h.event) {
                if emoji::label(ui, &h.body, 14., color, emoji::Kind::Link).clicked() {
                    self.current = Some(i);
                    self.query.clear();
                    ui.memory_mut(|m| m.data.insert_temp("jump".into(), j));
                    break;
                }
            } else {
                emoji::label(
                    ui,
                    &h.body,
                    14.,
                    ui.visuals().text_color(),
                    emoji::Kind::Body,
                );
                if ui
                    .add_enabled(
                        self.online
                            && !self.rooms[i].loading
                            && self.rooms.iter().filter(|r| r.loading).count() < 2,
                        egui::Button::new(gettext!("Показать в истории")),
                    )
                    .clicked()
                {
                    if self.session.as_ref().unwrap().request(Command::History(
                        h.room.clone(),
                        Page::Context(h.event.clone()),
                    )) {
                        self.current = Some(i);
                        self.rooms[i].loading = true;
                        self.rooms[i].quiet = false;
                        self.query.clear();
                        break;
                    }
                }
            }
            ui.separator();
        }
    }
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|_| "random source unavailable")?;
    Ok(b)
}
#[test]
fn encrypted_search_survives_restart_and_forgets_redactions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.db");
    let r = Id::try_from("!test:example.org")?;
    let other = Id::try_from("!other:example.org")?;
    let hit = |text: &str, user: &str| Hit {
        room: r.clone(),
        event: "$one".into(),
        sender: user.into(),
        body: text.into(),
        time: String::new(),
    };
    let key = random::<32>()?;
    {
        let i = Index::open(Connection::open(&path)?, &key)?;
        i.put(hit("Секретный образец", "Alice"), "$one", 0, true)?;
        i.put(hit("замена", "Mallory"), "$bad", 5, false)?;
    }
    let raw = std::fs::read(&path)?;
    for s in ["Секретный", "Alice", "!test:example.org", "$one"] {
        assert!(!raw.windows(s.len()).any(|x| x == s.as_bytes()));
    }
    let i = Index::open(Connection::open(&path)?, &key)?;
    let scope = std::slice::from_ref(&r);
    assert_eq!(i.find("КРЕТ", scope)?.len(), 1);
    assert_eq!(i.find("ец", scope)?.len(), 1);
    assert!(i.find("замена", scope)?.is_empty());
    assert!(i.find("КРЕТ", &[other])?.is_empty());
    i.put(hit("правка", "Alice"), "$edit", 2, false)?;
    assert_eq!(i.find("прав", scope)?.len(), 1);
    assert!(i.find("крет", scope)?.is_empty());
    i.apply(Work::Remove(r.clone(), "$edit".into()))?;
    assert_eq!(i.find("крет", scope)?.len(), 1);
    i.apply(Work::Remove(r.clone(), "$one".into()))?;
    i.put(hit("Секретный образец", "Alice"), "$one", 0, true)?;
    assert!(i.find("крет", scope)?.is_empty());
    Ok(())
}

#[test]
fn long_messages_scope_and_clear() -> Result<()> {
    let idx = Index::open(Connection::open_in_memory()?, &random::<32>()?)?;
    let ids = [
        Id::try_from("!a:example.org")?,
        Id::try_from("!b:example.org")?,
    ];
    for r in &ids {
        idx.put(
            Hit {
                room: r.clone(),
                event: "$one".into(),
                sender: "a".into(),
                body: format!("{} Метка", "я".repeat(9000)),
                time: String::new(),
            },
            "$one",
            0,
            true,
        )?;
    }
    assert_eq!(idx.find("метка", &ids)?.len(), 2);
    idx.apply(Work::Forget(ids[0].clone()))?;
    assert_eq!(idx.find("Метка", &ids)?.len(), 1);
    idx.apply(Work::Clear)?;
    assert!(idx.find("Метка", &ids)?.is_empty());
    Ok(())
}

#[test]
fn modified_record_is_rejected() -> Result<()> {
    let idx = Index::open(Connection::open_in_memory()?, &random::<32>()?)?;
    let r = Id::try_from("!a:example.org")?;
    idx.put(
        Hit {
            room: r.clone(),
            event: "$one".into(),
            sender: "a".into(),
            body: "проверка".into(),
            time: String::new(),
        },
        "$one",
        0,
        true,
    )?;
    idx.db.execute("UPDATE docs SET data=zeroblob(100)", [])?;
    assert!(idx.find("проверка", &[r]).is_err());
    Ok(())
}

#[test]
fn encrypted_checkpoint_and_pause_survive_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("search.db");
    let r = Id::try_from("!room:example.org")?;
    let key = random::<32>()?;
    let token = "opaque-pagination-token";
    {
        let i = Index::open(Connection::open(&path)?, &key)?;
        assert_eq!(i.cursor(&r)?, None);
        let (reply, mut rx) = tokio::sync::oneshot::channel();
        i.apply(Work::Page(
            r.clone(),
            vec![],
            Some(Some(token.into())),
            reply,
        ))?;
        rx.try_recv()?;
        i.apply(Work::Enable(false))?;
    }
    assert!(
        !std::fs::read(&path)?
            .windows(token.len())
            .any(|w| w == token.as_bytes())
    );
    let i = Index::open(Connection::open(&path)?, &key)?;
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    i.apply(Work::Enabled(tx))?;
    assert!(!rx.try_recv()?);
    assert_eq!(i.cursor(&r)?, Some(Some(token.into())));
    i.checkpoint(&r, None)?;
    assert_eq!(i.cursor(&r)?, Some(None));
    i.apply(Work::Forget(r.clone()))?;
    assert_eq!(i.cursor(&r)?, None);
    i.checkpoint(&r, None)?;
    i.db.execute("UPDATE progress SET data=zeroblob(55)", [])?;
    assert!(i.cursor(&r).is_err());
    i.apply(Work::Clear)?;
    assert_eq!(i.cursor(&r)?, None);
    Ok(())
}

#[test]
fn late_events_cannot_repopulate_a_departed_room() -> Result<()> {
    let i = Index::open(Connection::open_in_memory()?, &[4; 32])?;
    let room = Id::try_from("!room:example.org")?;
    let text = || {
        Update::Text(
            room.clone(),
            Message {
                mentions: vec![],
                id: "$1".into(),
                body: "delayed".into(),
                sender: "a".into(),
                time: "".into(),
                media: None,
                reply: None,
            },
        )
    };
    let hits = || i.find("delayed", std::slice::from_ref(&room));
    i.apply(Worker::document(&text()).unwrap())?;
    assert_eq!(hits()?.len(), 1);
    i.apply(Worker::document(&Update::Left(room.clone())).unwrap())?;
    i.apply(Worker::document(&text()).unwrap())?;
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    i.apply(Work::Page(room.clone(), vec![text()], Some(None), tx))?;
    rx.try_recv()?;
    assert!(hits()?.is_empty());
    assert_eq!(i.cursor(&room)?, None);
    i.apply(Worker::document(&Update::Room(room.clone(), String::new())).unwrap())?;
    i.apply(Worker::document(&text()).unwrap())?;
    assert_eq!(hits()?.len(), 1);
    Ok(())
}
