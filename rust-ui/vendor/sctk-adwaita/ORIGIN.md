# sctk-adwaita 0.10.1

Source: [upstream](https://github.com/PolyMeilex/sctk-adwaita/tree/d5f343c45c04d4a026db57f76760819b7325db00), from the crates.io archive with SHA-256
`b6277f0217056f77f1d8f49f2950ac6c278c0d607c45f5ee99328d792ede24ec`.
Includes the library sources, original manifest and MIT license. The embedded
Cantarell fallback font is covered by Cantarell-LICENSE (OFL 1.1).

TMTX uses the same logical header bounds for drawing and positioning the
Wayland window menu. Cinnamon tests the pointer against the exact anchor
on release. Its compositor may also send an invalid pointer position on
re-entry after dismissing the menu without moving the mouse. The workaround
in `src/pointer.rs` retains the last valid menu position for that case.
Explicit lifetime annotations keep local builds warning-free for this crate.

Run `cargo test --manifest-path rust-ui/Cargo.toml --locked -p sctk-adwaita --lib`.
On Cinnamon Wayland, right-click the title bar and release without moving.
Dismiss with Escape, repeat at the same spot, and test again maximized.
The menu should stay open until a command, outside click or Escape.
