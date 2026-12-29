// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, os::windows::process::CommandExt, path::Path};

pub(super) fn install(
    v: String,
    data: &[u8],
    sig: &[u8],
    report: impl Fn(State),
) -> Result<State, ()> {
    let dir = std::env::current_exe().map_err(|_| ())?;
    let dir = dir.parent().ok_or(())?;
    if !verified(dir, &v, data, sig)? {
        return Ok(State::Invalid);
    }
    let tmp = tempfile::tempdir().map_err(|_| ())?;
    let path = tmp.path().join("setup.exe");
    fs::write(&path, data).map_err(|_| ())?;
    report(State::Installing);
    // Per-user, side-by-side installation. The running binary and its loaded
    // libraries must remain intact until the user accepts the restart.
    let result = Command::new(path)
        .current_dir(tmp.path())
        .status()
        .map_err(|_| ())?;
    Ok(
        if result.success() && windows_exe(&v).is_some_and(|p| p.is_file()) {
            State::Updated(v)
        } else {
            State::Cancelled
        },
    )
}

// Sign the canonical sha256sum line so the package name, platform and version
// are authenticated together. Use ASCII relative arguments even for profiles
// with non-ASCII names (the bundled gpgv is a Win32 console application).
fn verified(dir: &Path, v: &str, data: &[u8], sig: &[u8]) -> Result<bool, ()> {
    let tmp = tempfile::tempdir().map_err(|_| ())?;
    let manifest = format!(
        "{}  {}\n",
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        filename("windows-x64", v)
    );
    fs::write(tmp.path().join("manifest"), manifest).map_err(|_| ())?;
    fs::write(tmp.path().join("signature"), sig).map_err(|_| ())?;
    fs::copy(dir.join("release.gpg"), tmp.path().join("release.gpg")).map_err(|_| ())?;
    Ok(Command::new(dir.join("gpgv.exe"))
        .current_dir(tmp.path())
        .creation_flags(0x08000000)
        .args([
            "--homedir",
            ".",
            "--keyring",
            "./release.gpg",
            "signature",
            "manifest",
        ])
        .output()
        .map_err(|_| ())?
        .status
        .success())
}

#[test]
#[ignore = "requires an isolated signing fixture"]
fn windows_signature() {
    let dir =
        std::path::PathBuf::from(std::env::var_os("TMTX_MATRIX_FIXTURES").unwrap()).join("sign");
    let sig = fs::read(dir.join("test.sig")).unwrap();
    assert!(verified(&dir, "0.1.0-34", b"fixture", &sig).unwrap());
    assert!(!verified(&dir, "0.1.0-35", b"fixture", &sig).unwrap());
    assert!(!verified(&dir, "0.1.0-34", b"changed", &sig).unwrap());
}
