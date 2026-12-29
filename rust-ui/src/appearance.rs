// SPDX-License-Identifier: GPL-3.0-or-later
use eframe::egui::*;
use std::{
    io::{Read, Write},
    path::PathBuf,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Appearance {
    pub palette: u8,
    pub dark: bool,
    pub intensity: u8,
    pub gradient: bool,
    pub pattern: bool,
    pub compact: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            palette: 0,
            dark: true,
            intensity: 2,
            gradient: true,
            pattern: true,
            compact: false,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Colors {
    pub base: Color32,
    pub ink: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub button: Color32,
    pub button_text: Color32,
    pub wall: Color32,
    pub end: Color32,
    pub sent: Color32,
    pub received: Color32,
    pub selected: Color32,
    pub soft: Color32,
    pub edge: Color32,
    pub warning: Color32,
}
fn rgb(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}
impl Appearance {
    pub fn path() -> Option<PathBuf> {
        #[cfg(windows)]
        let dir = PathBuf::from(std::env::var_os("APPDATA")?);
        #[cfg(unix)]
        let dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|v| PathBuf::from(v).join(".config"))
                    .filter(|p| p.is_absolute())
            })?;
        Some(dir.join("tmtx/appearance"))
    }
    pub fn load(path: &std::path::Path) -> Option<Self> {
        let mut bytes = [0; 7];
        let f = std::fs::File::open(path).ok()?;
        if !f.metadata().ok()?.is_file() {
            return None;
        }
        f.take(7).read_exact(&mut bytes).ok()?;
        let [
            1,
            palette @ 0..=5,
            dark @ 0..=1,
            intensity @ 0..=4,
            gradient @ 0..=1,
            pattern @ 0..=1,
            compact @ 0..=1,
        ] = bytes
        else {
            return None;
        };
        Some(Self {
            palette,
            dark: dark != 0,
            intensity,
            gradient: gradient != 0,
            pattern: pattern != 0,
            compact: compact != 0,
        })
    }
    pub fn save(self, path: &std::path::Path) -> std::io::Result<()> {
        let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&[
            1,
            self.palette,
            self.dark as u8,
            self.intensity,
            self.gradient as u8,
            self.pattern as u8,
            self.compact as u8,
        ])?;
        file.persist(path)?;
        Ok(())
    }
    pub fn colors(self) -> Colors {
        let d = self.dark;
        let [base, ink, dim, accent, button, wall, sent] = match (self.palette, d) {
            (3, true) => [
                0x1b2b42, 0xf2f7ff, 0xb6c9df, 0x88c8ff, 0x2266a8, 0x0d182a, 0x214f7a,
            ],
            (3, false) => [
                0xf9fcff, 0x192f4c, 0x495f79, 0x11579d, 0x1b62a6, 0xe2ecf7, 0xc3defa,
            ],
            (4, true) => [
                0x362531, 0xfff4f7, 0xe1bbc7, 0xffacc0, 0xa63c60, 0x21141f, 0x75334f,
            ],
            (4, false) => [
                0xfffafb, 0x3e1f31, 0x755065, 0x92294c, 0xa23259, 0xf6e5ec, 0xfbc9db,
            ],
            (5, true) => [
                0x202f29, 0xf4faf3, 0xb7d2c2, 0xa6dea5, 0x337046, 0x0f1c17, 0x325838,
            ],
            (5, false) => [
                0xfafdf7, 0x1a3326, 0x456452, 0x285e37, 0x326b44, 0xe5efdf, 0xc9e7bc,
            ],
            (1, true) => [
                0x222337, 0xf6f4ff, 0xb3b4d1, 0xc0adff, 0x7555d7, 0x17192b, 0x504486,
            ],
            (1, false) => [
                0xffffff, 0x27263f, 0x666480, 0x5941b9, 0x6650c4, 0xf0eefa, 0xded6ff,
            ],
            (2, true) => [
                0x252626, 0xf8f6f1, 0xbfb8ab, 0xffc068, 0xf8ac40, 0x191b1d, 0x614424,
            ],
            (2, false) => [
                0xfffefa, 0x292620, 0x74695c, 0x984408, 0xf8ac40, 0xf6f3eb, 0xffe6ac,
            ],
            (_, true) => [
                0x162530, 0xeff8fc, 0xa4bac5, 0x52e0cc, 0x007970, 0x0d1b25, 0x125754,
            ],
            _ => [
                0xffffff, 0x172d39, 0x546d7c, 0x006f69, 0x007971, 0xe3f2ef, 0xb4efdd,
            ],
        }
        .map(rgb);
        // Soften the standard preset without changing custom levels or Graphite.
        let (base, accent, button, wall, sent) = match (self.palette, self.intensity, d) {
            (0, 2, true) => (
                base,
                rgb(0x56cabb),
                rgb(0x106e69),
                rgb(0x101c25),
                rgb(0x174c4c),
            ),
            (0, 2, false) => (
                rgb(0xf8faf9),
                rgb(0x216761),
                rgb(0x176e69),
                rgb(0xe4eeec),
                rgb(0xc0e6dc),
            ),
            (1, 2, true) => (
                base,
                rgb(0xb3a4e5),
                rgb(0x6953ba),
                rgb(0x191a28),
                rgb(0x494171),
            ),
            (1, 2, false) => (
                rgb(0xf9f9fc),
                rgb(0x58479e),
                rgb(0x604eac),
                rgb(0xecebf3),
                rgb(0xdcd7f3),
            ),
            _ => (base, accent, button, wall, sent),
        };
        let t = self.intensity as f32 / 4.;
        let tint = if d { accent } else { button };
        let sent = if t < 0.5 {
            mix(sent, base, 0.6 - 1.2 * t)
        } else {
            mix(sent, tint, (t - 0.5) * 0.28)
        };
        let button_text = if self.palette == 2 {
            rgb(0x30200c)
        } else {
            Color32::WHITE
        };
        Colors {
            base,
            ink,
            dim,
            accent: mix(accent, ink, 0.28 * (1. - t)),
            button: mix(
                button,
                if self.palette == 2 {
                    base
                } else {
                    rgb(0x324151)
                },
                0.24 * (1. - t),
            ),
            button_text,
            wall,
            end: mix(wall, tint, 0.04 + t * 0.1),
            sent,
            received: if d {
                mix(base, ink, 0.105)
            } else {
                Color32::WHITE
            },
            selected: mix(base, tint, 0.10 + t * 0.12),
            soft: mix(base, ink, 0.055),
            edge: mix(base, ink, 0.12),
            warning: rgb(if d { 0xff9a94 } else { 0x9e2525 }),
        }
    }
    pub fn apply(self, ctx: &Context) {
        let c = self.colors();
        ctx.style_mut(|s| {
            let mut v = if self.dark {
                Visuals::dark()
            } else {
                Visuals::light()
            };
            v.window_corner_radius = 16.into();
            v.menu_corner_radius = 12.into();
            v.window_shadow = Shadow {
                offset: [0, 7],
                blur: 26,
                spread: 0,
                color: Color32::from_black_alpha(47),
            };
            v.popup_shadow = v.window_shadow;
            v.panel_fill = c.base;
            v.window_fill = c.base;
            v.extreme_bg_color = c.soft;
            v.faint_bg_color = c.soft;
            v.hyperlink_color = c.accent;
            v.override_text_color = Some(c.ink);
            v.selection.bg_fill = c.selected;
            v.selection.stroke = Stroke::new(1.5, c.accent);
            v.window_stroke = Stroke::new(1., c.edge);
            v.widgets.noninteractive.bg_stroke = Stroke::new(1., c.edge);
            v.widgets.noninteractive.fg_stroke.color = c.ink;
            for w in [
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                w.corner_radius = 8.into();
                w.fg_stroke.color = c.ink;
                w.weak_bg_fill = c.selected;
                w.bg_stroke.color = c.edge;
                w.expansion = 0.;
            }
            v.widgets.inactive.weak_bg_fill = c.soft;
            v.widgets.inactive.bg_fill = c.soft;
            v.widgets.hovered.bg_fill = c.selected;
            v.widgets.inactive.bg_stroke = Stroke::new(1., c.edge);
            v.widgets.hovered.bg_stroke = Stroke::new(1., mix(c.edge, c.accent, 0.28));
            s.spacing.window_margin = Margin::same(15);
            s.spacing.menu_margin = Margin::same(6);
            s.visuals = v;
        });
    }
}
pub fn texture(ctx: &Context, logo: bool) -> TextureHandle {
    let key = Id::new(("artwork", logo));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return t;
    }
    let bytes: &[u8] = if logo {
        include_bytes!("../icon.png")
    } else {
        include_bytes!("../nav.png")
    };
    let img = eframe::icon_data::from_png_bytes(bytes).expect("embedded icons");
    let t = ctx.load_texture(
        if logo { "TM" } else { "icons" },
        ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    t
}
pub fn icon(ui: &Ui, index: usize, at: Pos2, size: f32, color: Color32) {
    let uv = Rect::from_min_size(
        pos2((index % 4) as f32 * 0.25, (index / 4) as f32 * 0.25),
        vec2(0.25, 0.25),
    );
    ui.painter().image(
        texture(ui.ctx(), false).id(),
        Rect::from_center_size(at, Vec2::splat(size)),
        uv,
        color,
    );
}
pub fn gradient(p: &Painter, r: Rect, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    for (pt, col) in [
        (r.left_top(), a),
        (r.right_top(), mix(a, b, 0.35)),
        (r.right_bottom(), b),
        (r.left_bottom(), mix(a, b, 0.65)),
    ] {
        m.colored_vertex(pt, col)
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    for (name, data) in [
        (
            "regular",
            include_bytes!("../fonts/OpenSans-Regular.ttf").as_slice(),
        ),
        (
            "semibold",
            include_bytes!("../fonts/OpenSans-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
    }
    family.insert(0, "regular".into());
    fonts
        .families
        .insert(FontFamily::Proportional, family.clone());
    family[0] = "semibold".into();
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), family);
    ctx.set_fonts(fonts);
}

// A soft wash behind the login sheet, rendered in the active palette.
pub fn backdrop(ui: &Ui, prefs: Appearance) {
    let c = prefs.colors();
    let rect = ui.max_rect();
    if !prefs.gradient {
        return;
    }
    let mut mesh = Mesh::default();
    let n = 24;
    for y in 0..=n {
        for x in 0..=n {
            let uv = vec2(x as f32 / n as f32, y as f32 / n as f32);
            let light = |x, y| (-3.8 * (uv - vec2(x, y)).length_sq()).exp();
            let color = mix(
                mix(
                    c.wall,
                    c.accent,
                    light(0.08, 0.05) * if prefs.dark { 0.24 } else { 0.20 },
                ),
                c.sent,
                light(0.87, 0.95) * 0.84,
            );
            mesh.colored_vertex(rect.min + rect.size() * uv, color);
            if x < n && y < n {
                let v = y * (n + 1) + x;
                mesh.add_triangle(v, v + 1, v + n + 1);
                mesh.add_triangle(v + 1, v + n + 2, v + n + 1);
            }
        }
    }
    ui.painter().add(mesh);
}
pub fn background(ctx: &Context, prefs: Appearance) {
    let c = prefs.colors();
    // Paint the timeline and floating composer as a single continuous wallpaper.
    let r = ctx.available_rect();
    let painter = ctx.layer_painter(LayerId::background()).with_clip_rect(r);
    if prefs.gradient {
        gradient(&painter, r, c.wall, c.end)
    } else {
        painter.rect_filled(r, 0, c.wall);
    }
    if !prefs.pattern {
        return;
    }
    let stroke = Stroke::new(
        1.3,
        c.accent
            .gamma_multiply(if prefs.dark { 0.038 } else { 0.055 }),
    );
    for j in 0..(r.height() / 74.).ceil() as i32 {
        for i in 0..(r.width() / 94.).ceil() as i32 {
            let z = r.min
                + vec2(
                    29. + 94. * i as f32 + 32. * (j % 2) as f32,
                    35. + 74. * j as f32,
                );
            let line = |x, y, a, b| {
                painter.line_segment([z + vec2(x, y), z + vec2(a, b)], stroke);
            };
            match (i + j * 2) % 4 {
                0 => {
                    line(-9., 6., 0., -8.);
                    line(0., -8., 9., 6.);
                    line(-9., 6., 9., 6.)
                }
                1 => {
                    painter.circle_stroke(z, 5., stroke);
                }
                2 => {
                    line(-5., 0., 5., 0.);
                    line(0., -5., 0., 5.)
                }
                _ => {
                    line(-9., 0., 10., -7.);
                    line(10., -7., 3., 9.);
                    line(3., 9., 0., 3.);
                    line(0., 3., -9., 0.);
                    line(0., 3., 10., -7.);
                }
            }
        }
    }
}
pub fn avatar(ui: &Ui, at: Pos2, name: &str, group: bool) {
    let colors = [0xcd5365, 0x18867e, 0x7867c8, 0x377fb9, 0xab648e, 0xc37338];
    let hash = name
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    let tone = rgb(colors[hash % colors.len()]);
    let mut disc = Mesh::default();
    let top = mix(tone, Color32::WHITE, 0.24);
    let bottom = mix(tone, Color32::BLACK, 0.14);
    disc.colored_vertex(at, mix(top, bottom, 0.5));
    for i in 0..32 {
        let v = Vec2::angled(std::f32::consts::TAU * i as f32 / 32.);
        disc.colored_vertex(at + v * 19., mix(top, bottom, 0.5 + v.y * 0.5));
        disc.add_triangle(0, i + 1, (i + 1) % 32 + 1);
    }
    ui.painter().add(disc);
    if group {
        icon(ui, 3, at, 21., Color32::WHITE)
    } else {
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            name.trim_start_matches('@')
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase(),
            semibold(16.),
            Color32::WHITE,
        );
    }
}

// Both panes sample a single soft backdrop. Draw the blurred colour fields
// directly instead of reading back or blurring the native window each frame.
pub fn glass(ui: &Ui, prefs: Appearance, width: f32, rail: bool) {
    let c = prefs.colors();
    let r = ui.max_rect().expand(if rail { 0. } else { 9. });
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut m = Mesh::default();
    let nx = if rail { 4 } else { 12 };
    let ny = 22;
    for y in 0..=ny {
        for x in 0..=nx {
            let at = r.min + r.size() * vec2(x as f32 / nx as f32, y as f32 / ny as f32);
            let uv = vec2(at.x / width, (at.y - r.top()) / r.height().max(1.));
            let haze = |x, y| (-5. * (uv - vec2(x, y)).length_sq()).exp();
            let shade = if prefs.dark { c.accent } else { c.button };
            let other = rgb(match prefs.palette {
                1 => 0x799ee1,
                2 => 0xcb8967,
                3 => 0x627adb,
                4 => 0xe09b73,
                5 => 0x89b89e,
                _ => 0x649bd5,
            });
            let mut color = c.base;
            if prefs.gradient {
                color = mix(
                    color,
                    shade,
                    0.27 * haze(0., 0.06) + 0.20 * haze(0.85, 0.94),
                );
                color = mix(color, other, 0.25 * haze(0., 0.76));
            }
            m.colored_vertex(at, color);
            if x < nx && y < ny {
                let v = y * (nx + 1) + x;
                m.add_triangle(v, v + 1, v + nx + 1);
                m.add_triangle(v + 1, v + nx + 2, v + nx + 1);
            }
        }
    }
    p.add(m);
    p.rect_filled(r, 0, c.base.gamma_multiply(if rail { 0.41 } else { 0.67 }));
    let sheen = Color32::from_white_alpha(if prefs.dark { 19 } else { 150 });
    p.line_segment(
        [
            r.left_top() + vec2(0.5, 0.),
            r.left_bottom() + vec2(0.5, 0.),
        ],
        Stroke::new(1., sheen),
    );
    p.line_segment(
        [
            r.right_top() - vec2(0.5, 0.),
            r.right_bottom() - vec2(0.5, 0.),
        ],
        Stroke::new(1., c.ink.gamma_multiply(0.09)),
    );
}

#[derive(Default)]
pub struct ChatTransition {
    room: Option<super::Id>,
    started: Option<f64>,
}
impl ChatTransition {
    fn progress(&mut self, room: Option<&super::Id>, now: f64) -> f32 {
        if self.room.as_ref() != room {
            self.started = self.room.as_ref().and(room).map(|_| now);
            self.room = room.cloned();
        }
        let Some(start) = self.started else { return 1. };
        let t = ((now - start) / 0.16).clamp(0., 1.) as f32;
        if t >= 1. {
            self.started = None;
        }
        // Fade only the incoming timeline. Never cache previous chat contents.
        1. - 0.75 * (1. - t).powi(3)
    }
    pub fn opacity(&mut self, ctx: &Context, room: Option<&super::Id>) -> f32 {
        let opacity = self.progress(room, ctx.input(|i| i.time));
        if self.started.is_some() {
            ctx.request_repaint();
        }
        opacity
    }
}

#[test]
fn switching_rooms_restarts_only_the_incoming_fade() {
    let mut fade = ChatTransition::default();
    let a = super::Id::try_from("!a:example.org").unwrap();
    let b = super::Id::try_from("!b:example.org").unwrap();
    assert_eq!(fade.progress(Some(&a), 0.), 1.);
    let start = fade.progress(Some(&b), 1.);
    let mid = fade.progress(Some(&b), 1.06);
    assert!(start > 0. && mid > start && mid < 1.);
    assert_eq!(fade.progress(Some(&a), 1.07), start);
    assert_eq!(fade.progress(Some(&a), 1.24), 1.);
    assert!(fade.started.is_none());
}

pub fn sender_color(id: &str, dark: bool) -> Color32 {
    let colors = if dark {
        [0x90d6ff, 0xffbd91, 0x88e4c8, 0xdebaff, 0xffaec5, 0xc0e794]
    } else {
        [0x175e96, 0x8e4508, 0x006753, 0x684291, 0x962950, 0x44651e]
    };
    let index = id
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    rgb(colors[index % colors.len()])
}
