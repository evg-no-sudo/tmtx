// SPDX-License-Identifier: GPL-3.0-or-later
use reqwest::Url;
use std::collections::HashSet;

/// URI lists from Dolphin, Nautilus and Nemo. Never perform a cut or fetch a URL.
/// Reject the entire selection if a file cannot be represented safely.
pub fn local_files(data: &str) -> Option<Vec<String>> {
    if data.len() > 1024 * 1024 {
        return None;
    }
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for (i, line) in data.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') || (i == 0 && matches!(line, "copy" | "cut")) {
            continue;
        }
        if paths.len() >= 64 || line.chars().any(char::is_control) || !line.starts_with("file:/") {
            return None;
        }
        let url = Url::parse(line).ok()?;
        if url.host().is_some() || url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        let path = url.to_file_path().ok()?;
        let name = path.to_str()?;
        if !path.is_absolute() || name.starts_with("//") || name.chars().any(char::is_control)
            || !path.symlink_metadata().ok()?.is_file()
        {
            return None;
        }
        if seen.insert(name.to_owned()) {
            paths.push(name.to_owned());
        }
    }
    (!paths.is_empty()).then_some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_preserves_order_and_never_moves() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("отчёт #1.txt");
        let b = dir.path().join("b");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let u = Url::from_file_path(&a).unwrap();
        let v = Url::from_file_path(&b).unwrap();
        for prefix in ["", "copy\n", "cut\n"] {
            let list = format!("{prefix}# test\r\n{u}\r\n{v}\n{u}\n");
            assert_eq!(local_files(&list).unwrap(), [a.to_str().unwrap(), b.to_str().unwrap()]);
        }
        assert!(local_files(&format!("{u}\nhttps://example.org")).is_none());
        assert!(a.exists());
    }
    #[test]
    fn clipboard_rejects_non_files() {
        for s in ["", "file:///dev/null", "file:///tmp", "file://host/etc/passwd",
                  "file:///etc/passwd%00", "https://example.org", "file:relative"] {
            assert!(local_files(s).is_none());
        }
    }
}
