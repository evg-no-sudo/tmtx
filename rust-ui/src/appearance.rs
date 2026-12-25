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
        let dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|v| PathBuf::from(v).join(".config"))
                    .filter(|p| p.is_absolute())
            })?;
        Some(dir.join("tmtx-rust-preview/appearance"))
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
            palette @ 0..=2,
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
            v.widgets.inactive.bg_stroke = Stroke::new(1., mix(c.edge, c.dim, 0.46));
            v.widgets.hovered.bg_fill = c.selected;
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
pub fn scenery(ui: &Ui, r: Rect, prefs: Appearance) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let sky = match prefs.palette {
        1 => 0x8375e2,
        2 => 0xd7975c,
        _ => 0x24bcb1,
    };
    let sea = match prefs.palette {
        1 => 0x413b80,
        2 => 0x583f30,
        _ => 0x075462,
    };
    let a = mix(rgb(sky), rgb(sea), if prefs.dark { 0.65 } else { 0.08 });
    gradient(&p, r, a, if prefs.gradient { rgb(0xffd5a5) } else { a });
    let point = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    p.circle_filled(point(0.79, 0.34), r.height() * 0.13, rgb(0xffefc6));
    let water = rgb(sea);
    for (i, (x, y, w)) in [
        (0.8, 0.34, 0.35),
        (0.14, 0.16, 0.37),
        (0.96, 0.22, 0.31),
        (0.29, 0.39, 0.35),
        (0.65, 0.48, 0.34),
    ]
    .into_iter()
    .enumerate()
    {
        p.add(Shape::convex_polygon(
            vec![point(x - w, 0.76), point(x, y), point(x + w, 0.76)],
            mix(a, water, 0.35 + i as f32 * 0.13),
            Stroke::NONE,
        ));
        if y < 0.3 {
            let d = w * 0.24;
            let h = (0.76 - y) * 0.24;
            for (l, z) in [(-d, -0.01), (d, 0.01)] {
                p.add(Shape::convex_polygon(
                    vec![point(x, y), point(x + l, y + h), point(x + z, y + h * 0.73)],
                    rgb(0xf6f6ed),
                    Stroke::NONE,
                ));
            }
        }
    }
    gradient(
        &p,
        Rect::from_min_max(point(0., 0.74), r.max),
        mix(a, water, 0.62),
        water,
    );
    for i in 0..9 {
        let x = (i * 17 % 51) as f32 / 100. + 0.26;
        let y = 0.76 + i as f32 * 0.025;
        p.line_segment(
            [point(x, y), point(x + 0.07, y)],
            Stroke::new(1., Color32::from_white_alpha(66)),
        );
    }
    for s in [0., 1.] {
        let x = |t: f32| if s == 0. { t } else { 1. - t };
        p.add(Shape::convex_polygon(
            vec![point(s, 0.55), point(x(0.44), 1.), point(s, 1.)],
            water,
            Stroke::NONE,
        ));
        for i in 0..26 {
            let t = i as f32 * 0.015;
            let y = 0.59 + t;
            let h = 0.04 + (i * 7 % 11) as f32 * 0.008;
            p.add(Shape::convex_polygon(
                vec![
                    point(x(t - 0.013), y),
                    point(x(t), y - h),
                    point(x(t + 0.013), y),
                ],
                water,
                Stroke::NONE,
            ));
        }
    }
    let small = r.height() < 100.;
    let center = r.center() - vec2(0., if small { 10. } else { 13. });
    p.circle_filled(
        center,
        if small { 20. } else { 28. },
        Color32::from_white_alpha(245),
    );
    p.image(
        texture(ui.ctx(), true).id(),
        Rect::from_center_size(center, Vec2::splat(if small { 30. } else { 42. })),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    p.text(
        center + vec2(0., if small { 33. } else { 45. }),
        Align2::CENTER_CENTER,
        "TMTX",
        FontId::proportional(if small { 14. } else { 18. }),
        Color32::WHITE,
    );
}
pub fn background(ui: &Ui, prefs: Appearance) {
    let c = prefs.colors();
    let r = ui.max_rect().expand(16.);
    if prefs.gradient {
        gradient(ui.painter(), r, c.wall, c.end)
    }
    if !prefs.pattern {
        return;
    }
    let stroke = Stroke::new(
        1.3,
        c.accent
            .gamma_multiply(if prefs.dark { 0.09 } else { 0.13 }),
    );
    for j in 0..(r.height() / 74.).ceil() as i32 {
        for i in 0..(r.width() / 94.).ceil() as i32 {
            let z = r.min
                + vec2(
                    29. + 94. * i as f32 + 32. * (j % 2) as f32,
                    35. + 74. * j as f32,
                );
            let line = |x, y, a, b| {
                ui.painter()
                    .line_segment([z + vec2(x, y), z + vec2(a, b)], stroke);
            };
            match (i + j * 2) % 4 {
                0 => {
                    line(-9., 6., 0., -8.);
                    line(0., -8., 9., 6.);
                    line(-9., 6., 9., 6.)
                }
                1 => {
                    ui.painter().circle_stroke(z, 5., stroke);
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
    ui.painter()
        .circle_filled(at, 19., rgb(colors[hash % colors.len()]));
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
            FontId::proportional(17.),
            Color32::WHITE,
        );
    }
}
