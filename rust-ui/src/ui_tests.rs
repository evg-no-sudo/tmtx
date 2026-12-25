// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
struct Screen {
    ctx: Context,
    app: Preview,
    text: Vec<(String, Rect)>,
    bounds: Rect,
}
impl Screen {
    fn new(w: f32, h: f32) -> Self {
        let ctx = Context::default();
        configure(&ctx);
        let mut screen = Self {
            ctx,
            app: Preview::demo(),
            text: vec![],
            bounds: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
        };
        screen.settle();
        screen
    }
    fn frame(&mut self, events: Vec<Event>) {
        let output = self.ctx.run(
            RawInput {
                screen_rect: Some(self.bounds),
                events,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
        self.text = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
    fn find(&self, key: &str) -> Rect {
        self.text
            .iter()
            .rev()
            .find(|(t, _)| t == key)
            .unwrap_or_else(|| panic!("missing {key}: {:?}", self.text))
            .1
    }
    fn click(&mut self, p: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: p,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }
    fn left(&mut self, label: &str) {
        self.click(self.find(label).center(), PointerButton::Primary);
    }
    fn right(&mut self, label: &str) {
        self.click(self.find(label).center(), PointerButton::Secondary);
    }
}
#[test]
fn popup_follows_click_and_acts_on_right_message() {
    for (w, h) in [(720., 480.), (1120., 820.), (1600., 900.)] {
        let mut s = Screen::new(w, h);
        let p = pos2(
            w - 32.,
            s.find("Мне нравится бирюзовый. А тебе?").center().y,
        );
        s.click(p, PointerButton::Secondary);
        let r = s.find("Ответить");
        assert!(
            s.bounds.contains_rect(r) && p.x - r.left() < 320. && r.left() > 300.,
            "{p:?} {r:?}"
        );
        s.left("Ответить");
        assert_eq!(s.app.rooms[0].reply.as_deref(), Some("$demo1"));
        s.left("Отменить ответ");
        assert!(s.app.rooms[0].reply.is_none());
    }
}
#[test]
fn room_popup_and_drafts() {
    let mut s = Screen::new(1120., 820.);
    s.app.rooms[0].draft = "Секрет".into();
    s.settle();
    let p = s.find("Готовы четыре варианта для панели.").center();
    s.click(p, PointerButton::Secondary);
    assert_eq!(s.app.current, 0);
    assert!(s.find("Открыть чат").min.distance(p) < 40.);
    s.left("Поиск в комнате");
    assert_eq!(s.app.current, 1);
    assert!(!s.app.global);
    s.frame(vec![Event::Text("панели".into())]);
    assert_eq!(s.app.matches(), [(1, 0)]);
    assert_eq!(s.app.rooms[0].draft, "Секрет");
}
#[test]
fn reaction_toggle_and_escape() {
    let mut s = Screen::new(1120., 820.);
    for expected in [1, 0] {
        s.right("Какой значок лучше видно в трее?");
        s.left("Нравится");
        assert_eq!(s.app.rooms[0].reactions.len(), expected);
    }
    s.left("Прочтения и реакции");
    s.find("Ответить");
    s.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    s.settle();
    assert!(s.text.iter().all(|(t, _)| t != "Ответить"));
}
#[test]
fn composer_popup_opens_upwards() {
    let mut s = Screen::new(720., 480.);
    let p = s.find("Сообщение").center();
    s.click(p, PointerButton::Secondary);
    let r = s.find("Выделить всё");
    assert!(r.bottom() < p.y && p.y - r.bottom() < 35. && (r.left() - p.x).abs() < 20.);
}
#[test]
fn login_and_recovery_controls() {
    let mut s = Screen::new(720., 480.);
    s.app = Preview::default();
    s.settle();
    for label in [
        "Войти",
        "Продолжить сохранённый сеанс",
        "Сохранить новый сеанс в системной связке ключей",
    ] {
        assert!(s.bounds.contains_rect(s.find(label)));
    }
    s.left("Сохранить новый сеанс в системной связке ключей");
    assert!(s.app.remember);
    s.left("Войти");
    assert!(s.app.session.is_none());
}
#[test]
fn secret_hidden_in_login() {
    let mut s = Screen::new(1120., 820.);
    s.app = Preview::default();
    s.app.password = Zeroizing::new("sample-placeholder".into());
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains("sample-placeholder")));
}
