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
enum Work {
    Put(Hit, String, u64, bool),
    Remove(Id, String),
    Forget(Id),
    Find(u64, String, Vec<Id>),
    Clear,
}
struct Index {
    db: Connection,
    tags: Zeroizing<[u8; 32]>,
    cipher: XChaCha20Poly1305,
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
        CREATE TABLE IF NOT EXISTS gone(room BLOB,event BLOB PRIMARY KEY);")?;
        let key = Zeroizing::new(blake3::derive_key("TMTX search payload v1", secret));
        Ok(Self {
            db,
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
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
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
        let row = tx.last_insert_rowid();
        let lower = h.body.to_lowercase().chars().collect::<Vec<_>>();
        let mut stmt = tx.prepare_cached("INSERT OR IGNORE INTO terms VALUES(?,?)")?;
        // Long bodies use a common fallback bucket to bound write amplification.
        if lower.len() > 4096 {
            stmt.execute(params![&[] as &[u8], row])?;
        } else {
            for gram in lower.windows(3) {
                let word = self.tag("term", &gram.iter().collect::<String>());
                stmt.execute(params![&word[..16], row])?;
            }
        }
        drop(stmt);
        tx.commit()?;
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
    fn apply(&self, w: Work) -> Result<Option<Update>> {
        match w {
            Work::Put(h, e, t, editable) => self.put(h, &e, t, editable)?,
            Work::Clear => {
                self.db
                    .execute_batch("BEGIN; DELETE FROM docs; COMMIT; VACUUM;")?;
                return Ok(Some(Update::Notice("Поисковый индекс очищен")));
            }
            Work::Forget(r) => {
                let room = self.tag("room", r.as_str());
                self.db.execute("DELETE FROM docs WHERE room=?", [room])?;
                self.db.execute("DELETE FROM gone WHERE room=?", [room])?;
            }
            Work::Remove(r, e) => {
                let id = self.tag(r.as_str(), &e);
                let tx = self.db.unchecked_transaction()?;
                tx.execute(
                    "INSERT OR IGNORE INTO gone VALUES(?,?)",
                    params![self.tag("room", r.as_str()), id],
                )?;
                tx.execute("DELETE FROM docs WHERE event=?1 OR target=?1", [id])?;
                tx.commit()?;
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
                for w in rx {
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
    pub fn observe(&self, u: &Update) {
        match u {
            Update::Text(r, m) | Update::Sent(r, m) => self.send(Work::Put(
                Hit {
                    room: r.clone(),
                    event: m.id.clone(),
                    body: m.body.clone(),
                    sender: m.sender.clone(),
                    time: m.time.clone(),
                },
                m.id.clone(),
                0,
                m.media.is_none(),
            )),
            Update::Edited(r, target, id, who, text, ts) => self.send(Work::Put(
                Hit {
                    room: r.clone(),
                    event: target.clone(),
                    body: text.clone(),
                    sender: who.clone(),
                    time: String::new(),
                },
                id.clone(),
                *ts,
                false,
            )),
            Update::Removed(r, e) => self.send(Work::Remove(r.clone(), e.clone())),
            Update::Left(r) => self.send(Work::Forget(r.clone())),
            Update::History(_, _, _, items) => {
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
    due: Option<std::time::Instant>,
}
impl Search {
    pub fn invalidate(&mut self) {
        self.last = None;
        self.serial += 1;
        self.hits.clear();
        self.pending = false;
    }
    pub fn failed(&mut self) {
        self.invalidate();
        self.failed = true;
    }
    pub fn results(&mut self, n: u64, h: Vec<Hit>) {
        if n == self.serial {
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
                ui.label("Индекс недоступен. Поиск по открытым сообщениям.");
            }
            let hits = self.matches();
            if hits.is_empty() {
                ui.label("Совпадений нет");
            }
            for (i, j) in hits {
                ui.colored_label(color, &self.rooms[i].title);
                if ui
                    .link(self.rooms[i].body(&self.rooms[i].visible()[j]))
                    .clicked()
                {
                    self.current = i;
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
            .filter(|(i, r)| self.nav.includes(r) && (self.global || *i == self.current))
            .filter_map(|(_, r)| r.id.clone())
            .collect::<Vec<_>>();
        let key = (self.query.trim().to_lowercase(), rooms);
        if s.last.as_ref() != Some(&key) {
            s.invalidate();
            s.last = Some(key.clone());
            s.due = Some(std::time::Instant::now() + std::time::Duration::from_millis(220));
        }
        if let Some(t) = s.due {
            if t > std::time::Instant::now() {
                ui.ctx()
                    .request_repaint_after(t.saturating_duration_since(std::time::Instant::now()));
            } else if self
                .session
                .as_ref()
                .unwrap()
                .request(Command::Find(s.serial, key.0, key.1))
            {
                s.due = None;
                s.pending = true;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if s.pending || s.due.is_some() {
            ui.label("Поиск…");
            return;
        }
        if s.hits.is_empty() {
            ui.label("Совпадений нет");
        }
        if s.hits.len() == 100 {
            ui.label("Первые 100 результатов");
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
                if ui.link(&h.body).clicked() {
                    self.current = i;
                    self.query.clear();
                    ui.memory_mut(|m| m.data.insert_temp("jump".into(), j));
                    break;
                }
            } else {
                ui.add(egui::Label::new(&h.body).wrap().selectable(true));
                ui.small("Из индекса · вне открытой страницы");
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
