// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(unix)]
#[path = "../release.rs"]
mod release;
#[cfg(unix)]
use release::*;
#[cfg(unix)]
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

#[cfg(unix)]
fn run(program: &str, args: &[&str], input: Option<&str>) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir("/")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/root")
        .env("LANG", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(data) = input {
        child.stdin.take()?.write_all(data.as_bytes()).ok()?;
    }
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(unix)]
fn deb_version(target: &str, v: &str) -> String {
    if let Some(release) = target.strip_prefix("debian") {
        format!("{v}+deb{release}")
    } else {
        format!("{v}+ubuntu{target}")
    }
}

#[test]
#[cfg(unix)]
fn deb_versions() {
    assert_eq!(deb_version("24.04", "0.1.0-25"), "0.1.0-25+ubuntu24.04");
    for release in ["10", "11", "12", "13"] {
        assert_eq!(
            deb_version(&format!("debian{release}"), "0.1.0-25"),
            format!("0.1.0-25+deb{release}")
        );
    }
}

#[cfg(unix)]
fn install(v: &str) -> Option<()> {
    let lock = fs::File::open(DIR).ok()?;
    lock.try_lock().ok()?;
    let (target, current) = installed()?;
    if version(v)? <= version(&current)? {
        return None;
    }
    let mut stream = io::stdin().lock();
    let mut len = [0; 4];
    stream.read_exact(&mut len).ok()?;
    let n = u32::from_be_bytes(len) as usize;
    if !(1..=8192).contains(&n) {
        return None;
    }
    let tmp = tempfile::Builder::new()
        .prefix("tmtx-")
        .tempdir_in("/var/tmp")
        .ok()?;
    let path = tmp.path().join(filename(&target, v));
    let sig = tmp.path().join(format!("{}.sig", filename(&target, v)));
    let mut bytes = vec![0; n];
    stream.read_exact(&mut bytes).ok()?;
    fs::write(&sig, bytes).ok()?;
    let size = io::copy(
        &mut stream.take(LIMIT + 1),
        &mut fs::File::create(&path).ok()?,
    )
    .ok()?;
    if !(1..=LIMIT).contains(&size) || !verify(&sig, &path) {
        return None;
    }
    let pkg = path.to_str()?;
    if target == "arch" {
        let info = run("/usr/bin/bsdtar", &["-xOf", pkg, ".PKGINFO"], None)?;
        for (k, val) in [("pkgname", NAME), ("pkgver", v), ("arch", "x86_64")] {
            let fields: Vec<_> = info
                .lines()
                .filter_map(|s| s.strip_prefix(&format!("{k} = ")))
                .collect();
            if fields != [val] {
                return None;
            }
        }
        // A package name and signature alone do not identify the release channel.
        // Require the current client's platform marker before invoking pacman.
        if run(
            "/usr/bin/bsdtar",
            &["-xOf", pkg, "usr/lib/tmtx/target"],
            None,
        )? != format!("arch {v}")
        {
            return None;
        }
        let query = || run("/usr/bin/pacman", &["-Q", NAME], None);
        if query()? != format!("{NAME} {current}") {
            return None;
        }
        let ring = tmp.path().join("keys");
        fs::create_dir(&ring).ok()?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ring, fs::Permissions::from_mode(0o700)).ok()?;
        let ring = ring.to_str()?;
        let gpg = |more: &[&str], input| {
            run(
                "/usr/bin/gpg",
                &[
                    &[
                        "--no-options",
                        "--homedir",
                        ring,
                        "--batch",
                        "--no-autostart",
                    ][..],
                    more,
                ]
                .concat(),
                input,
            )
        };
        gpg(&["--import", &format!("{DIR}/release.gpg")], None)?;
        gpg(
            &["--import-ownertrust"],
            Some("B0087791464AF8BD10BB8F571BD49CAAD78228ED:6:\n"),
        )?;
        gpg(&["--check-trustdb"], None)?;
        run(
            "/usr/bin/pacman",
            &["--gpgdir", ring, "-U", "--noconfirm", pkg],
            None,
        )?;
        if query()? != format!("{NAME} {v}") {
            return None;
        }
    } else {
        let expected = deb_version(&target, v);
        let query = || {
            run(
                "/usr/bin/dpkg-query",
                &["-W", "-f=${Status} ${Version}", NAME],
                None,
            )
        };
        if query()? != format!("install ok installed {}", deb_version(&target, &current)) {
            return None;
        }
        for (field, val) in [
            ("Package", NAME),
            ("Version", expected.as_str()),
            ("Architecture", "amd64"),
        ] {
            if run("/usr/bin/dpkg-deb", &["-f", pkg, field], None)? != val {
                return None;
            }
        }
        // The signed local file pins TMTX. Let APT resolve its dependencies
        // from the administrator's configured sources, without removals.
        run(
            "/usr/bin/apt-get",
            &[
                "-y",
                "--no-remove",
                "--no-install-recommends",
                "install",
                pkg,
            ],
            None,
        )?;
        if query()? != format!("install ok installed {expected}") {
            return None;
        }
    }
    Some(())
}
#[cfg(unix)]
fn main() {
    if !Path::new(DIR).is_dir() || std::env::args().nth(1).and_then(|v| install(&v)).is_none() {
        std::process::exit(1)
    }
}

#[cfg(windows)]
fn main() {
    std::process::exit(1)
}
