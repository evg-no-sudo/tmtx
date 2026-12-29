// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(unix)]
use std::{path::Path, process::Command};

#[cfg(unix)]
pub const DIR: &str = "/usr/lib/tmtx";
pub const NAME: &str = "tmtx";
#[cfg(windows)]
pub const LIMIT: u64 = 256 * 1024 * 1024;
#[cfg(unix)]
pub const LIMIT: u64 = 128 * 1024 * 1024;

pub fn version(text: &str) -> Option<[u32; 4]> {
    let (main, rev) = text.split_once('-')?;
    let nums: Vec<_> = main
        .split('.')
        .chain([rev])
        .map(|s| {
            if s.len() > 9
                || !s.bytes().all(|c| c.is_ascii_digit())
                || (s.len() > 1 && s.starts_with('0'))
            {
                return None;
            }
            s.parse::<u32>().ok()
        })
        .collect::<Option<_>>()?;
    let parsed: [u32; 4] = nums.try_into().ok()?;
    (parsed[3] > 0).then_some(parsed)
}

#[cfg(windows)]
pub fn installed() -> Option<(String, String)> {
    let exe = std::env::current_exe().ok()?;
    let v = exe.parent()?.file_name()?.to_str()?;
    (exe == windows_exe(v)?).then(|| ("windows-x64".into(), v.into()))
}

#[cfg(windows)]
pub fn windows_exe(v: &str) -> Option<std::path::PathBuf> {
    version(v)?;
    let base = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    base.is_absolute()
        .then(|| base.join("Programs").join("TMTX").join(v).join("tmtx.exe"))
}
#[cfg(unix)]
pub fn installed() -> Option<(String, String)> {
    let data = std::fs::read_to_string(format!("{DIR}/target")).ok()?;
    let (target, current) = data.trim().split_once(' ')?;
    version(current)?;
    matches!(
        target,
        "arch" | "24.04" | "26.04" | "debian10" | "debian11" | "debian12" | "debian13"
    )
    .then(|| (target.into(), current.into()))
}

pub fn filename(target: &str, v: &str) -> String {
    if target == "windows-x64" {
        format!("{NAME}-{v}-windows-x64.exe")
    } else if target == "arch" {
        format!("{NAME}-{v}-x86_64.pkg.tar.zst")
    } else if target.starts_with("debian") {
        format!("{NAME}_{v}-{target}_amd64.deb")
    } else {
        format!("{NAME}_{v}-ubuntu{target}_amd64.deb")
    }
}

#[cfg(unix)]
pub fn verify(sig: &Path, package: &Path) -> bool {
    Command::new("/usr/bin/gpgv")
        .env_clear()
        .arg("--keyring")
        .arg(format!("{DIR}/release.gpg"))
        .arg(sig)
        .arg(package)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn debian_and_ubuntu_have_distinct_package_identities() {
        for release in ["10", "11", "12", "13"] {
            let target = format!("debian{release}");
            assert_eq!(
                filename(&target, "0.1.0-25"),
                format!("{NAME}_0.1.0-25-debian{release}_amd64.deb")
            );
        }
    }
    #[test]
    fn strict_versions() {
        assert!(version("0.1.0-10") > version("0.1.0-9"));
        for bad in [
            "0.1.0-0",
            "0.1-1",
            "1.2.3-5.0",
            "1.02.3-1",
            "1.2.3-1/../",
            "01.2.3-1",
            "0.1.0-+1",
        ] {
            assert_eq!(version(bad), None);
        }
    }
}
