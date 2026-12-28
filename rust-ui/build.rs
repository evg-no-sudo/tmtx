// SPDX-License-Identifier: GPL-3.0-or-later
use std::{env, path::PathBuf, process::Command};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for language in ["en", "de", "es", "fr"] {
        let catalog = format!("po/{language}.po");
        println!("cargo:rerun-if-changed={catalog}");
        let status = Command::new("msgfmt")
            .args(["--check", "--check-format", "-o"])
            .arg(out.join(format!("{language}.mo")))
            .arg(&catalog)
            .status()
            .expect("Install GNU gettext (msgfmt) to build TMTX");
        assert!(status.success(), "Invalid gettext catalog {catalog}");
    }
}
