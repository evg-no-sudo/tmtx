// SPDX-License-Identifier: GPL-3.0-or-later
use std::{
    fs,
    path::{Path, PathBuf},
};

// The original profile keeps both its path and its credential target. Additional
// profiles have opaque local IDs, independent of server, login and display name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Slot(Option<u128>);
impl Slot {
    pub fn fresh() -> Option<Self> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        Some(Self(Some(u128::from_le_bytes(bytes))))
    }
    pub fn name(self) -> String {
        self.0
            .map_or_else(|| "default".into(), |id| format!("account-{id:032x}"))
    }
    fn parse(name: &str) -> Option<Self> {
        if name == "default" {
            return Some(Self::default());
        }
        let id = name.strip_prefix("account-")?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let slot = Self(Some(u128::from_str_radix(id, 16).ok()?));
        (slot.name() == name).then_some(slot)
    }
    pub(super) fn root(self, base: PathBuf) -> PathBuf {
        if self.0.is_none() {
            base
        } else {
            base.join(self.name())
        }
    }
    pub fn saved(self) -> bool {
        super::profile_dir().is_some_and(|base| self.exists(&base))
    }
    fn exists(self, base: &Path) -> bool {
        let dir = self.root(base.to_owned());
        dir.symlink_metadata().is_ok_and(|m| m.is_dir())
            && dir
                .join("store")
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
    }
    fn discover(base: &Path) -> Vec<Self> {
        let mut slots = vec![];
        if Self::default().exists(base) {
            slots.push(Self::default())
        }
        if let Ok(entries) = fs::read_dir(base) {
            for e in entries.flatten() {
                if let Some(slot) = e.file_name().to_str().and_then(Self::parse)
                    && slot.0.is_some()
                    && slot.exists(base)
                {
                    slots.push(slot);
                }
            }
        }
        slots.sort_unstable();
        if let Ok(bytes) = fs::read_to_string(base.join("active-account"))
            && let Some(last) = Self::parse(&bytes)
            && let Some(i) = slots.iter().position(|s| *s == last)
        {
            slots.swap(0, i);
        }
        slots
    }
    pub fn all() -> Vec<Self> {
        super::profile_dir().map_or_else(Vec::new, |path| Self::discover(&path))
    }
    pub fn remember(self) {
        if let Some(base) = super::profile_dir()
            && self.exists(&base)
        {
            let _ = self.write_at(&base);
        }
    }
    fn write_at(self, base: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut temp = tempfile::NamedTempFile::new_in(base)?;
        temp.write_all(self.name().as_bytes())?;
        temp.persist(base.join("active-account"))?;
        Ok(())
    }
}

#[test]
fn legacy_and_extra_profiles_have_distinct_paths_and_survive_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let old = Slot::default();
    let new = Slot::fresh().unwrap();
    assert_eq!(old.name(), "default");
    assert_eq!(old.root(base.into()), base);
    assert_ne!(old, new);
    for id in [old, new] {
        fs::create_dir_all(id.root(base.into()).join("store")).unwrap();
    }
    fs::create_dir_all(base.join("account-not-an-id/store")).unwrap();
    fs::create_dir(base.join(Slot::fresh().unwrap().name())).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(base, base.join(Slot::fresh().unwrap().name())).unwrap();
    assert_eq!(Slot::discover(base), [old, new]);
    new.write_at(base).unwrap();
    assert_eq!(Slot::discover(base), [new, old]);
    fs::remove_dir(new.root(base.into()).join("store")).unwrap();
    assert_eq!(Slot::discover(base), [old]);
}
