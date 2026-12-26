// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep only a small index. The encrypted SDK media store owns the images.
use super::*;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::Aead};
use matrix_sdk::ruma::exports::serde_json;

pub(super) const KEY: &[u8] = b"tmtx.avatar-index.v1";
const LIMIT: usize = 128;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Record {
    pub source: Source,
    pub uri: Option<OwnedMxcUri>,
    // Only global profiles need polling. Room avatars follow /sync.
    pub checked: Option<i64>,
}

impl Record {
    pub fn refresh_in(&self) -> Option<Duration> {
        self.checked.map(|ts| {
            let age = chrono::Utc::now().timestamp().saturating_sub(ts);
            if age < 0 {
                Duration::ZERO
            } else {
                REFRESH.saturating_sub(Duration::from_secs(age as u64))
            }
        })
    }
}

pub(super) struct Recent {
    cipher: XChaCha20Poly1305,
    pub entries: Vec<Record>,
}

impl Recent {
    pub async fn open(client: &Client, secret: &[u8]) -> Self {
        // StateStore custom values are opaque, including on encrypted SQLite stores.
        let key = Zeroizing::new(blake3::derive_key("TMTX avatar index v1", secret));
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let entries = client
            .state_store()
            .get_custom_value(KEY)
            .await
            .ok()
            .flatten()
            .filter(|data| data.len() <= MAX_BYTES + 40)
            .and_then(|data| {
                let (nonce, body) = data.split_first_chunk::<24>()?;
                let clear = Zeroizing::new(cipher.decrypt(nonce.into(), body).ok()?);
                serde_json::from_slice::<Vec<Record>>(&clear).ok()
            })
            .filter(|entries| entries.len() <= LIMIT)
            .unwrap_or_default();
        Self { cipher, entries }
    }

    pub async fn remember(&mut self, client: &Client, record: Record) {
        self.entries.retain(|entry| entry.source != record.source);
        self.entries.insert(0, record);
        self.entries.truncate(LIMIT);
        let Ok(clear) = serde_json::to_vec(&self.entries) else {
            return;
        };
        let clear = Zeroizing::new(clear);
        let mut nonce = [0; 24];
        if clear.len() > MAX_BYTES || getrandom::fill(&mut nonce).is_err() {
            return;
        }
        let Ok(body) = self.cipher.encrypt((&nonce).into(), clear.as_slice()) else {
            return;
        };
        let _ = client
            .state_store()
            .set_custom_value_no_read(KEY, [nonce.as_slice(), &body].concat())
            .await;
    }
}
