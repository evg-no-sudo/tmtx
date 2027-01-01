// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
struct Screen {
    ctx: Context,
    app: Preview,
    text: Vec<(String, Rect)>,
    boxes: Vec<(egui::Color32, Rect)>,
    bounds: Rect,
}
impl Screen {
    fn new(w: f32, h: f32) -> Self {
        let ctx = Context::default();
        configure(&ctx);
        let mut screen = Self {
            ctx,
            app: Preview {
                current: Some(0),
                ..Preview::demo()
            },
            text: vec![],
            boxes: vec![],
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
        self.boxes = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) => Some((r.fill, r.rect)),
                _ => None,
            })
            .collect();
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
    fn hover_encryption(&mut self) {
        // Leave time after a history button click before hovering the label.
        self.settle();
        let label = self.find("Сквозное шифрование");
        self.frame(vec![Event::PointerMoved(label.center())]);
        for _ in 0..40 {
            self.frame(vec![]);
        }
    }
    fn jump_button(&self) -> Option<Rect> {
        self.ctx
            .read_response(egui::Id::new("chat-jump-to-latest"))
            .map(|r| r.rect)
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
    assert_eq!(s.app.current, Some(0));
    assert!(s.find("Открыть чат").min.distance(p) < 40.);
    s.left("Поиск в комнате");
    assert_eq!(s.app.current, Some(1));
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
        assert!(!s.text.iter().any(|(t, _)| t == "Нравится"));
        let reply = s.find("Ответить");
        s.click(
            pos2(reply.left() - 24., reply.center().y - 45.),
            PointerButton::Primary,
        );
        assert_eq!(s.app.rooms[0].reactions.len(), expected);
    }
    s.left("10:38");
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
    for label in ["Войти", "Дополнительные параметры"] {
        assert!(s.bounds.contains_rect(s.find(label)));
    }
    assert!(s.app.login_mode() == Mode::Save);
    assert!(!s.text.iter().any(|(t, _)| t.contains("связке")
        || t.contains("сохранённый сеанс")
        || t == "Временный сеанс"));
    s.left("Дополнительные параметры");
    s.left("Временный сеанс");
    assert!(s.app.login_mode() == Mode::Temporary);
    s.left("Дополнительные параметры");
    s.left("Войти временно");
    assert!(s.app.session.is_none());
    s.left("Дополнительные параметры");
    s.left("Временный сеанс");
    assert!(s.app.login_mode() == Mode::Save);
}
#[test]
fn retry_is_only_offered_after_failed_resume() {
    let mut s = Screen::new(720., 480.);
    let retry = "Продолжить сохранённый сеанс";
    s.app = Preview::default();
    s.app.apply(Update::End("Ошибка входа"));
    s.settle();
    assert!(!s.text.iter().any(|(label, _)| label == retry));
    s.app.resume_pending = true;
    s.app.apply(Update::End(
        "Связка ключей недоступна. Проверьте Secret Service и secret-tool.",
    ));
    s.settle();
    assert!(s.bounds.contains_rect(s.find(retry)));
    s.app.apply(Update::Online(true));
    s.app.apply(Update::End("Сеанс завершён."));
    s.settle();
    assert!(!s.text.iter().any(|(label, _)| label == retry));
}
#[test]
fn secret_hidden_in_login() {
    let mut s = Screen::new(1120., 820.);
    s.app = Preview::default();
    s.app.password = Zeroizing::new("sample-placeholder".into());
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains("sample-placeholder")));
}

#[test]
fn older_pages_preserve_live_events_and_draft() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "test".into()));
    let text = |n: usize| {
        Update::Text(
            id.clone(),
            Message {
                mentions: vec![],
                media: None,
                time: "12:00".into(),
                id: format!("$e{n}"),
                sender: "@a:example.org".into(),
                reply: None,
                body: format!("текст {n}").into(),
            },
        )
    };
    for i in 0..500 {
        p.apply(text(i));
    }
    p.rooms[0].draft = "ответ".into();
    p.apply(Update::History(
        id.clone(),
        Page::Recent,
        Some("t1".into()),
        (400..500).map(text).collect(),
    ));
    p.apply(Update::History(
        id.clone(),
        Page::Older("t1".into()),
        Some("t2".into()),
        (300..400).map(text).collect(),
    ));
    p.apply(text(500));
    assert_eq!(p.rooms[0].visible().len(), 100);
    assert_eq!(p.rooms[0].visible()[0].id, "$e300");
    p.apply(Update::Removed(id.clone(), "$e301".into()));
    assert_eq!(p.rooms[0].visible().len(), 99);
    p.apply(Update::History(
        id.clone(),
        Page::Older("t2".into()),
        Some("t1".into()),
        vec![],
    ));
    assert!(p.rooms[0].archive.as_ref().unwrap().next.is_none());
    p.apply(Update::History(
        id.clone(),
        Page::Newer("t1".into()),
        Some("t2".into()),
        vec![text(300), text(300)],
    ));
    assert_eq!(p.rooms[0].visible().len(), 1);
    p.rooms[0].close_history();
    assert_eq!(p.rooms[0].visible().last().unwrap().id, "$e500");
    assert_eq!(p.rooms[0].draft, "ответ");
    assert_eq!(p.rooms[0].visible().len(), 499);
}

#[test]
fn failed_history_retry_keeps_old_page() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "test".into()));
    p.apply(Update::History(
        id.clone(),
        Page::Recent,
        Some("first".into()),
        vec![],
    ));
    p.rooms[0].loading = true;
    p.apply(Update::HistoryFailed(id, "Ошибка"));
    assert!(!p.rooms[0].loading);
    assert_eq!(
        p.rooms[0].archive.as_ref().unwrap().next.as_deref(),
        Some("first")
    );
}

#[test]
fn navigate_empty_history_and_return_to_live_chat() {
    for width in [720., 1120.] {
        let mut s = Screen::new(width, 600.);
        let id = Id::try_from("!r:example.org").unwrap();
        let (session, mut rx) = Session::fixture();
        s.app.rooms[0].id = Some(id.clone());
        s.app.session = Some(session);
        s.app.online = true;
        s.settle();
        s.left("История");
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::History(_, Page::Recent))
        ));
        s.app.apply(Update::History(
            id.clone(),
            Page::Recent,
            Some("t".into()),
            vec![],
        ));
        s.settle();
        s.find("На этой странице нет текстовых сообщений.");
        s.left("Раньше");
        assert!(matches!(rx.try_recv(),Ok(Command::History(_,Page::Older(t))) if t=="t"));
        s.app.apply(Update::History(
            id.clone(),
            Page::Older("t".into()),
            None,
            vec![Update::Undecrypted(id.clone(), "$pending".into())],
        ));
        s.settle();
        s.find("Начало доступной истории");
        assert!(
            !s.text
                .iter()
                .any(|(t, _)| t.starts_with("Не удалось расшифровать"))
        );
        s.hover_encryption();
        assert!(
            s.text
                .iter()
                .any(|(t, _)| t.starts_with("Не удалось расшифровать"))
        );
        s.left("Позже");
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::History(_, Page::Recent))
        ));
        s.app.apply(Update::History(
            id.clone(),
            Page::Recent,
            Some("t".into()),
            vec![],
        ));
        s.settle();
        s.left("К чату");
        assert!(s.app.rooms[0].archive.is_none());
        s.find("Какой значок лучше видно в трее?");
    }
}
#[test]
fn recovery_phrase_is_not_trimmed_and_is_cleared_on_cancel() {
    let mut s = Screen::new(1000., 700.);
    let id = Id::try_from("!r:example.org").unwrap();
    let (session, mut rx) = Session::fixture();
    s.app.rooms[0].id = Some(id.clone());
    s.app.session = Some(session);
    s.app.online = true;
    s.settle();
    let phrase = "  Фраза  с пробелами\u{200b}  ";
    s.left("Восстановить");
    s.left("Парольная фраза");
    s.app.recovery = Zeroizing::new(phrase.into());
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains(phrase)));
    s.click(
        pos2(
            s.bounds.center().x + 198.,
            s.find("Парольная фраза").center().y + 90.,
        ),
        PointerButton::Primary,
    );
    assert!(s.app.reveal);
    s.left("Отмена");
    assert!(!s.app.reveal && s.app.recovery.is_empty());
    s.left("Восстановить");
    s.app.recovery = Zeroizing::new(phrase.into());
    s.settle();
    s.left("Восстановить ключи");
    assert!(matches!(rx.try_recv(),Ok(Command::Recover(key)) if key.as_str()==phrase));
    assert!(s.app.recovery.is_empty() && s.app.unlocking);
}

#[test]
fn late_keys_preserve_order_and_respect_redactions() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "Room".into()));
    let text = |event: &str| {
        Update::Text(
            id.clone(),
            Message {
                mentions: vec![],
                media: None,
                time: "12:00".into(),
                id: event.into(),
                body: event.into(),
                reply: None,
                sender: "A".into(),
            },
        )
    };
    let missing = |e: &str| Update::Undecrypted(id.clone(), e.into());
    let resolved = |e: &str| Update::Resolved(id.clone(), e.into(), Some(Box::new(text(e))));
    let items = || {
        vec![
            text("$a"),
            missing("$b"),
            missing("$c"),
            missing("$d"),
            text("$e"),
        ]
    };
    for u in items() {
        p.apply(u)
    }
    p.apply(Update::History(id.clone(), Page::Recent, None, items()));
    p.apply(Update::Removed(id.clone(), "$a".into()));
    p.apply(Update::Removed(id.clone(), "$c".into()));
    for e in ["$d", "$c", "$b", "$d"] {
        p.apply(resolved(e));
    }
    let r = &p.rooms[0];
    for list in [&r.messages[..], r.visible()] {
        assert_eq!(
            list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["$b", "$d", "$e"]
        );
    }
    assert!(r.missing.0.is_empty() && r.archive.as_ref().unwrap().missing.0.is_empty());
    p.apply(Update::History(
        id.clone(),
        Page::Recent,
        None,
        vec![missing("$old")],
    ));
    p.rooms[0].close_history();
    p.apply(resolved("$old"));
    assert!(!p.rooms[0].has_target("$old"));
}

#[test]
fn missing_keys_only_appear_in_header_tooltip_until_resolved() {
    for width in [720., 1200.] {
        let mut s = Screen::new(width, 700.);
        let id = Id::try_from("!r:example.org").unwrap();
        let (session, _rx) = Session::fixture();
        s.app.rooms[0].id = Some(id.clone());
        s.app.session = Some(session);
        s.app.online = true;
        s.settle();
        let header = s.find("Сквозное шифрование");
        let warning = |s: &Screen| {
            s.text
                .iter()
                .any(|(t, _)| t.starts_with("Не удалось расшифровать событий: 1."))
        };
        s.app.apply(Update::Undecrypted(id.clone(), "$m".into()));
        s.settle();
        assert_eq!(s.find("Сквозное шифрование"), header);
        assert!(!warning(&s));
        s.hover_encryption();
        assert!(warning(&s));
        s.find(id.as_str());
        s.app.apply(Update::Resolved(
            id.clone(),
            "$m".into(),
            Some(Box::new(Update::Text(
                id,
                Message {
                    mentions: vec![],
                    media: None,
                    time: "12:00".into(),
                    id: "$m".into(),
                    body: "Получили ключ".into(),
                    sender: "A".into(),
                    reply: None,
                },
            ))),
        ));
        s.settle();
        s.find("Получили ключ");
        s.find("!r:example.org");
        assert!(!warning(&s));
    }
}

#[test]
fn redactions_win_over_an_inflight_history_page() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "Room".into()));
    p.rooms[0].loading = true;
    for target in ["$visible", "$later"] {
        p.apply(Update::Removed(id.clone(), target.into()));
    }
    p.apply(Update::History(
        id.clone(),
        Page::Recent,
        None,
        vec![
            Update::Text(
                id.clone(),
                Message {
                    mentions: vec![],
                    media: None,
                    time: "12:00".into(),
                    id: "$visible".into(),
                    sender: "a".into(),
                    body: "removed".into(),
                    reply: None,
                },
            ),
            Update::Undecrypted(id, "$later".into()),
        ],
    ));
    let a = p.rooms[0].archive.as_ref().unwrap();
    assert!(a.messages.is_empty() && a.missing.0.is_empty());
}

#[test]
fn verification_requires_separate_consent_and_exact_prompt() {
    use verification::{Answer, Dialog, Stage};
    for width in [720., 1120.] {
        let mut s = Screen::new(width, 620.);
        let (session, mut commands) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.settle();
        s.left("Настройки");
        s.left("Проверить устройство");
        assert!(matches!(commands.try_recv(), Ok(Command::Verify)));
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        s.app.apply(Update::Verification(Dialog {
            stage: Stage::Invite("DEVICE".into()),
            answer: Some(tx),
        }));
        s.settle();
        assert!(rx.try_recv().is_err());
        s.left("Принять запрос");
        assert!(matches!(rx.try_recv(), Ok(Answer::Accept)));
        for (key, expected) in [
            ("Не совпадают", Answer::Mismatch),
            ("Отменить проверку", Answer::Cancel),
            ("Все 7 совпадают", Answer::Match),
        ] {
            let (tx, mut rx) = tokio::sync::oneshot::channel();
            s.app.apply(Update::Verification(Dialog {
                stage: Stage::Compare("DEVICE".into(), [("🐶", "Собака"); 7]),
                answer: Some(tx),
            }));
            s.settle();
            assert!(s.bounds.contains_rect(s.find("7 · Собака")));
            assert!(rx.try_recv().is_err());
            s.left(key);
            assert!(rx.try_recv().unwrap() == expected);
            assert!(s.app.verification.as_ref().unwrap().answer.is_none());
        }
        s.app.apply(Update::Verification(Dialog {
            stage: Stage::Finished(verification::SUCCESS),
            answer: None,
        }));
        s.settle();
        s.find(verification::SUCCESS);
        assert!(s.app.verification.is_none());
    }
}

#[test]
fn all_matrix_sas_symbols_render() {
    let s = Screen::new(720., 480.);
    let symbols = "🐶🐱🦁🐎🦄🐷🐘🐰🐼🐓🐧🐢🐟🐙🦋🌷🌳🌵🍄🌏🌙☁🔥🍌🍎🍓🌽🍕🎂❤😀🤖🎩👓🔧🎅👍☂⌛⏰🎁💡📕✏📎✂🔒🔑🔨☎🏁🚂🚲✈🚀🏆⚽🎸🎺🔔⚓🎧📁📌";
    let atlas = verification::atlas(&s.ctx);
    assert_eq!(atlas.size(), [576, 576]);
    let mut seen = BTreeSet::new();
    for c in symbols.chars() {
        let cell = verification::cell(&c.to_string()).unwrap();
        assert!(seen.insert((cell.min.x.to_bits(), cell.min.y.to_bits())));
        assert_eq!(cell, verification::cell(&format!("{c}\u{fe0f}")).unwrap());
        assert!(Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)).contains_rect(cell));
    }
    assert_eq!(seen.len(), 64);
}

#[test]
fn choose_space_and_filter_without_losing_drafts() {
    let mut s = Screen::new(1000., 700.);
    s.app.rooms[0].draft = "Сохранить".into();
    s.settle();
    s.left("Все пространства");
    s.left("Работа");
    assert_eq!(s.app.current, None);
    s.left("Готовы четыре варианта для панели.");
    assert_eq!(s.app.current, Some(1));
    assert!(!s.text.iter().any(|(t, _)| t == "Анна"));
    s.left("Личные");
    assert_eq!(s.app.current, None);
    s.left("Скину вечером");
    assert_eq!(s.app.current, Some(2));
    s.left("Комнаты");
    assert_eq!(s.app.current, None);
    s.left("Готовы четыре варианта для панели.");
    assert_eq!(s.app.current, Some(1));
    s.left("Новые");
    assert_eq!(s.app.current, Some(1));
    s.left("Все");
    s.left("Пространства");
    s.left("Друзья");
    assert_eq!(s.app.current, None);
    s.left("Анна");
    assert_eq!(s.app.current, Some(0));
    assert_eq!(s.app.rooms[0].draft, "Сохранить");
    s.click(pos2(40., 20.), PointerButton::Primary);
    assert!(s.app.appearance.compact);
    s.click(pos2(20., 20.), PointerButton::Primary);
    assert!(!s.app.appearance.compact);
}

#[test]
fn nested_spaces_remove_children_and_break_cycles() {
    let mut app = Preview::demo();
    let a = Id::try_from("!a:example.org").unwrap();
    let b = Id::try_from("!b:example.org").unwrap();
    app.nav.space = Some(a.clone());
    app.apply(Update::Space(a.clone(), "A".into(), vec![b.clone()]));
    app.apply(Update::Space(
        b.clone(),
        "B".into(),
        vec![a.clone(), app.rooms[1].id.clone().unwrap()],
    ));
    assert!(app.nav.includes(&app.rooms[1]));
    assert!(!app.nav.includes(&app.rooms[0]));
    app.query = "панели".into();
    assert_eq!(app.matches(), [(1, 0)]);
    app.apply(Update::Left(b));
    assert!(app.matches().is_empty());
    app.apply(Update::Left(a));
    assert_eq!(app.matches().len(), 2);
}

#[test]
fn appearance_changes_persist_across_logout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("appearance");
    let mut s = Screen::new(720., 480.);
    s.app.config = Some(path.clone());
    s.left("Настройки");
    s.left("Светлая");
    s.left("Аврора");
    s.left("Градиент фона");
    s.left("Узор в чате");
    s.left("Только значки в боковой панели");
    s.left("Готово");
    let a = s.app.appearance;
    assert!(!a.dark && !a.gradient && !a.pattern && a.compact && a.palette == 1);
    assert_eq!(appearance::Appearance::load(&path), Some(a));
    s.app.apply(Update::End("Выход"));
    assert_eq!(s.app.appearance, a);
    std::fs::write(&path, [1, 99, 3, 7, 9, 0, 0]).unwrap();
    assert!(appearance::Appearance::load(&path).is_none());
}

#[test]
fn all_palette_levels_have_readable_text() {
    let luminance = |c: egui::Color32| {
        let v = egui::Rgba::from(c);
        0.2126 * v.r() + 0.7152 * v.g() + 0.0722 * v.b() + 0.05
    };
    for palette in 0..6 {
        for dark in [false, true] {
            for intensity in 0..5 {
                let a = appearance::Appearance {
                    palette,
                    dark,
                    intensity,
                    ..Default::default()
                };
                let c = a.colors();
                for (text, bg) in [
                    (c.ink, c.base),
                    (c.ink, c.received),
                    (c.ink, c.sent),
                    (c.ink, c.selected),
                    (c.dim, c.base),
                    (c.accent, c.base),
                    (c.warning, c.wall),
                    (c.warning, c.end),
                    (c.button_text, c.button),
                ] {
                    let ratio = luminance(text) / luminance(bg);
                    assert!(
                        ratio.max(1. / ratio) >= 4.5,
                        "{a:?} {text:?} {bg:?} {ratio}"
                    );
                }
            }
        }
    }
}

#[test]
fn reaction_survives_until_late_key_but_not_after_redaction() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "Room".into()));
    p.apply(Update::Undecrypted(id.clone(), "$m".into()));
    p.apply(Update::Reaction(
        id.clone(),
        "$a".into(),
        "$m".into(),
        "👍".into(),
        "@a:example.org".into(),
    ));
    p.apply(Update::History(
        id.clone(),
        Page::Recent,
        None,
        vec![Update::Undecrypted(id.clone(), "$m".into())],
    ));
    p.rooms[0].close_history();
    p.apply(Update::Resolved(
        id.clone(),
        "$m".into(),
        Some(Box::new(Update::Text(
            id.clone(),
            Message {
                mentions: vec![],
                media: None,
                time: "10:00".into(),
                id: "$m".into(),
                body: "ok".into(),
                sender: "@b:example.org".into(),
                reply: None,
            },
        ))),
    ));
    assert_eq!(p.rooms[0].reaction_summary()["$m"]["👍"].len(), 1);
    p.apply(Update::Removed(id, "$m".into()));
    assert!(p.rooms[0].reactions.is_empty());
}

#[test]
fn connecting_does_not_overlay_device_controls_on_logout() {
    let mut s = Screen::new(720., 480.);
    let (session, _rx) = Session::fixture();
    s.app = Preview {
        session: Some(session),
        ..Default::default()
    };
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t == "Выйти"));
    s.left("Настройки");
    assert!(s.bounds.contains_rect(s.find("Выйти")));
    assert!(!s.text.iter().any(|(t, _)| t == "Проверить устройство"));
    s.app
        .apply(Update::Identity("@test:example.org".into(), "TEST".into()));
    s.settle();
    assert!(!s.find("Выйти").intersects(s.find("Проверить устройство")));
    s.left("Выйти");
    s.find("Выйти из аккаунта?");
    s.left("Отмена");
    assert!(!s.app.stopping && !s.app.settings);
    s.find("Синхронизируем чаты…");
}

#[test]
fn floating_composer_keeps_controls_at_the_bottom_and_sends_once() {
    for width in [720., 1200.] {
        let mut s = Screen::new(width, 480.);
        let (session, mut rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.app.backup_ready = true;
        s.settle();
        s.left("Сообщение");
        let id = s.ctx.memory(|m| m.focused()).unwrap();
        let control = |s: &Screen, name| s.ctx.read_response(id.with(name)).unwrap().rect;
        let clip = control(&s, "paperclip");
        let smile = control(&s, "smile");
        let editor = s.ctx.read_response(id).unwrap().rect;
        assert!(clip.right() <= editor.left() && editor.right() <= smile.left());
        let body = "Сообщение 👋\n".repeat(18);
        s.frame(vec![Event::Paste(body.clone())]);
        s.settle();
        let send = control(&s, "send");
        assert!(s.bounds.contains_rect(send) && send.left() > smile.right());
        assert_eq!(clip, control(&s, "paperclip"));
        assert_eq!(smile, control(&s, "smile"));
        assert_eq!(send.center().y, clip.center().y);
        let tall = s.ctx.read_response(id).unwrap().interact_rect;
        assert!(tall.top() < editor.top() && tall.top() > editor.top() - 120.);
        s.click(send.center(), PointerButton::Primary);
        assert!(
            matches!(rx.try_recv(), Ok(Command::Send(_, msg)) if msg.body.trim() == body.trim())
        );
        assert!(rx.try_recv().is_err());
        assert!(s.app.rooms[0].draft.is_empty());
        assert_eq!(editor, s.ctx.read_response(id).unwrap().rect);
        s.click(smile.center(), PointerButton::Primary);
        assert!(egui::Popup::is_id_open(&s.ctx, id.with("emojis")));
    }
}

#[test]
fn attachment_button_opens_a_menu_without_reading_or_sending() {
    for width in [720., 1200.] {
        let mut s = Screen::new(width, 480.);
        let (session, mut commands) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.app.rooms[0].draft = "черновик".into();
        s.settle();
        s.left("черновик");
        let draft = s.ctx.memory(|m| m.focused()).unwrap();
        let button = s.ctx.read_response(draft.with("paperclip")).unwrap().rect;
        s.click(button.center(), PointerButton::Primary);
        for label in ["Фото или видео", "Файл", "Вставить из буфера обмена"]
        {
            let item = s.find(label);
            assert!(s.bounds.contains_rect(item) && item.bottom() < button.top());
        }
        assert!(!s.app.paste.busy());
        s.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        s.settle();
        assert!(
            !s.text
                .iter()
                .any(|(t, _)| t == "Фото или видео" || t == "Отправить вложения")
        );
        assert!(commands.try_recv().is_err());
        assert_eq!(s.app.rooms[0].draft, "черновик");
    }
}

#[test]
fn attachments_require_explicit_confirmation_and_keep_the_draft() {
    let mut s = Screen::new(720., 480.);
    let (session, mut commands) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.rooms[0].draft = "черновик".into();
    let id = s.app.rooms[0].id.clone().unwrap();
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("file.txt");
    std::fs::write(&path, b"test").unwrap();
    for action in ["cancel", "click", "enter"] {
        let confirm = action != "cancel";
        if confirm {
            s.app.apply(Update::Online(true));
            s.app.apply(Update::Online(false));
        }
        s.app.paste.start(
            &s.ctx,
            id.clone(),
            paste::Source::Dropped(vec![path.clone()]),
        );
        for _ in 0..50 {
            s.settle();
            if s.text.iter().any(|(t, _)| t == "Отправить вложения") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(commands.try_recv().is_err());
        if confirm {
            if action == "enter" {
                let key = |pressed, modifiers| Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                s.frame(vec![
                    key(true, Modifiers::SHIFT),
                    key(false, Modifiers::SHIFT),
                ]);
                assert!(commands.try_recv().is_err());
                s.frame(vec![
                    key(true, Modifiers::NONE),
                    key(false, Modifiers::NONE),
                ]);
                s.frame(vec![
                    key(true, Modifiers::NONE),
                    key(false, Modifiers::NONE),
                ]);
            } else {
                s.left("Отправить вложения");
            }
            assert!(
                matches!(commands.try_recv(),Ok(Command::Upload(r,files)) if r==id && files[0].name=="file.txt")
            );
            assert!(commands.try_recv().is_err());
            s.app.apply(Update::FilesQueued(id.clone(), 1));
        } else {
            s.left("Отмена");
            assert!(commands.try_recv().is_err());
        }
        s.settle();
        assert_eq!(s.app.rooms[0].draft, "черновик");
    }
}

#[test]
fn edits_follow_sender_and_redactions() {
    let mut p = Preview::demo();
    let id = p.rooms[0].id.clone().unwrap();
    let body = |p: &Preview| p.rooms[0].body(&p.rooms[0].messages[1]).to_owned();
    let initial = body(&p);
    for (event, who, text, ts) in [
        ("$1", "Вы", "правка", 1),
        ("$2", "Собеседник", "подмена", 3),
        ("$3", "Вы", "новый", 2),
    ] {
        p.apply(Update::Edited(
            id.clone(),
            "$demo1".into(),
            event.into(),
            who.into(),
            text.into(),
            ts,
        ));
    }
    assert_eq!(body(&p), "новый");
    p.apply(Update::Removed(id.clone(), "$3".into()));
    assert_eq!(body(&p), "правка");
    p.apply(Update::Removed(id, "$1".into()));
    assert_eq!(body(&p), initial);
}

#[test]
fn mixed_selection_respects_permission_changes() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut commands) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let room = &mut s.app.rooms[0];
    room.selected = BTreeSet::from(["$demo0".into(), "$demo1".into()]);
    room.rights.own = true;
    s.settle();
    s.find("Выбрано: 2");
    s.find("Переслать");
    assert!(!s.text.iter().any(|(t, _)| t == "Удалить"));
    s.app.rooms[0].rights.others = true;
    s.settle();
    s.left("Удалить");
    s.settle();
    assert!(s.app.prompt.is_some());
    assert!(commands.try_recv().is_err());
    s.left("Отмена");
    assert!(commands.try_recv().is_err());
}

#[test]
fn indexed_search_filters_and_rejects_late_answers() {
    let mut screen = Screen::new(1000., 700.);
    let (session, mut commands) = Session::fixture();
    screen.app.session = Some(session);
    screen.app.online = true;
    screen.app.query = "ТЕСТ".into();
    screen.settle();
    std::thread::sleep(std::time::Duration::from_millis(250));
    screen.settle();
    let Command::Find(n, q, ids) = commands.try_recv().unwrap() else {
        panic!("missing query")
    };
    assert_eq!(q, "тест");
    assert!(ids.len() > 1);
    let room = screen.app.rooms[0].id.clone().unwrap();
    screen.app.global = false;
    screen.settle();
    screen.app.apply(Update::Hits(
        n,
        vec![search::Hit {
            room: room.clone(),
            event: "$old".into(),
            sender: "a".into(),
            body: "устаревший результат".into(),
            time: "".into(),
        }],
    ));
    std::thread::sleep(std::time::Duration::from_millis(250));
    screen.settle();
    let Command::Find(new, _, rooms) = commands.try_recv().unwrap() else {
        panic!("missing local query")
    };
    assert_eq!(rooms, [room.clone()]);
    assert_ne!(n, new);
    assert!(!screen.text.iter().any(|(t, _)| t.contains("устаревший")));
    screen.app.apply(Update::Hits(
        new,
        vec![search::Hit {
            room: room.clone(),
            event: "$old".into(),
            sender: "a".into(),
            body: "тест истории".into(),
            time: "".into(),
        }],
    ));
    screen.settle();
    let before = screen.find("тест истории");
    screen
        .app
        .apply(Update::Backfill(true, "Обработано страниц — 1".into()));
    screen.settle();
    assert_eq!(screen.find("тест истории"), before);
    std::thread::sleep(std::time::Duration::from_millis(240));
    screen
        .app
        .apply(Update::Backfill(true, "Обработано страниц — 2".into()));
    screen.settle();
    assert_eq!(screen.find("тест истории"), before);
    let Command::Find(refresh, _, _) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert_ne!(refresh, new);
    screen
        .app
        .apply(Update::Removed(room.clone(), "$old".into()));
    screen.app.apply(Update::Hits(
        refresh,
        vec![search::Hit {
            room,
            event: "$old".into(),
            sender: "a".into(),
            body: "тест истории".into(),
            time: String::new(),
        }],
    ));
    screen.settle();
    assert!(!screen.text.iter().any(|(t, _)| t.contains("тест истории")));
}

#[test]
fn quiet_room_resumes_without_losing_live_messages() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    let mut old = s.app.rooms[0].messages[0].clone();
    old.id = "$earlier".into();
    let duplicate = s.app.rooms[0].messages[1].clone();
    s.app.apply(Update::Quiet(id.clone()));
    s.settle();
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::History(_, Page::Resume))
    ));
    s.app.apply(Update::History(
        id.clone(),
        Page::Resume,
        None,
        vec![Update::Text(id.clone(), old), Update::Text(id, duplicate)],
    ));
    s.settle();
    let room = &s.app.rooms[0];
    assert!(room.archive.is_none() && !room.loading);
    assert_eq!(room.visible().len(), 4);
    assert_eq!(room.visible()[0].id, "$earlier");
    assert_eq!(room.visible().last().unwrap().id, "$demo2");
    assert!(rx.try_recv().is_err());
}

#[test]
fn archived_match_opens_context_and_preserves_draft() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut commands) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.query = "контекст".into();
    s.app.rooms[0].draft = "черновик".into();
    s.settle();
    std::thread::sleep(std::time::Duration::from_millis(250));
    s.settle();
    let Command::Find(n, _, _) = commands.try_recv().unwrap() else {
        panic!()
    };
    let room = s.app.rooms[0].id.clone().unwrap();
    s.app.apply(Update::Hits(
        n,
        vec![search::Hit {
            room: room.clone(),
            event: "$old".into(),
            sender: "a".into(),
            body: "контекст".into(),
            time: String::new(),
        }],
    ));
    s.settle();
    s.left("Показать в истории");
    assert!(matches!(commands.try_recv(),Ok(Command::History(_,Page::Context(t))) if t=="$old"));
    let mut msg = s.app.rooms[0].messages[0].clone();
    msg.id = "$old".into();
    s.app.apply(Update::History(
        room.clone(),
        Page::Context(msg.id.clone()),
        None,
        vec![Update::Text(room, msg)],
    ));
    s.settle();
    s.find("Найденное сообщение");
    s.left("К чату");
    assert!(s.app.rooms[0].archive.is_none());
    assert_eq!(s.app.rooms[0].draft, "черновик");
}

#[test]
fn verification_waits_for_backup_and_recovers_visible_room_once() {
    for ready_first in [true, false] {
        let mut s = Screen::new(1000., 700.);
        let (session, mut rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        let id = s.app.rooms[0].id.clone().unwrap();
        s.app.rooms.truncate(1);
        s.app.rooms[0].messages.clear();
        if ready_first {
            s.app.apply(Update::BackupReady(true));
        }
        s.app.apply(Update::Verification(verification::Dialog {
            stage: verification::Stage::Finished(verification::SUCCESS),
            answer: None,
        }));
        s.app.apply(Update::Undecrypted(id.clone(), "$old".into()));
        if !ready_first {
            s.settle();
            s.find("Не расшифровано · 1");
            assert!(rx.try_recv().is_err());
            assert!(
                !s.text
                    .iter()
                    .any(|(t, _)| t.contains("Ключ резервной копии"))
            );
            s.hover_encryption();
            assert!(
                s.text
                    .iter()
                    .any(|(t, _)| t.contains("Ключ резервной копии"))
            );
            s.app.apply(Update::BackupReady(true));
        }
        s.settle();
        assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,true,_,true)) if r==id));
        s.app.apply(Update::KeysChecked(id.clone(), false));
        s.app.apply(Update::KeysFinished(id.clone()));
        s.app.apply(Update::BackupReady(true));
        s.settle();
        assert!(
            !s.app.rooms[0].loading
                && matches!(rx.try_recv(), Ok(Command::RefreshIndex))
                && rx.try_recv().is_err()
        );
        s.app.apply(Update::BackupReady(false));
        s.app.apply(Update::BackupReady(true));
        s.settle();
        assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,true,_,true)) if r==id));
    }
}

#[test]
fn burst_of_sync_events_yields_to_the_window() {
    let mut screen = Screen::new(1000., 700.);
    let (mut session, _rx) = Session::fixture();
    let (out, events) = std::sync::mpsc::channel();
    session.events = events;
    screen.app.session = Some(session);
    screen.app.online = true;
    for n in 1..=4096 {
        out.send(Update::Progress(n, 4096)).unwrap();
    }
    screen.frame(vec![]);
    assert!((1..4096).contains(&screen.app.progress.0));
    screen.left("Восстановить");
    assert!(screen.app.recovery_open);
    assert!(
        screen
            .bounds
            .contains_rect(screen.find("Восстановление переписки"))
    );
    screen.left("Отмена");
    assert!(!screen.app.recovery_open);
    for _ in 0..96 {
        if screen.app.progress.0 == 4096 {
            break;
        }
        screen.frame(vec![]);
    }
    assert_eq!(screen.app.progress, (4096, 4096));
}

#[test]
fn pinned_order_dates_and_earlier_page() {
    let mut s = Screen::new(1120., 820.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    let other = s.app.rooms[1].id.clone().unwrap();
    s.app
        .apply(Update::ChatFlags(other.clone(), Some(0.1), false));
    s.app.apply(Update::ChatFlags(id.clone(), Some(0.8), false));
    assert_eq!(&s.app.chat_order()[..2], &[1, 0]);
    s.app.rooms[0].messages[0].time = "2025-03-17 13:15".into();
    s.settle();
    s.find("17.03.2025");
    s.right("Готовы четыре варианта для панели.");
    s.left("Открепить чат");
    assert!(matches!(rx.try_recv(),Ok(Command::Favourite(r,false)) if r==other));
    let mut early = s.app.rooms[0].messages[0].clone();
    early.id = "$previous".into();
    early.time = "2025-03-16 23:45".into();
    let duplicate = s.app.rooms[0].messages[0].clone();
    s.app.apply(Update::History(
        id.clone(),
        Page::Prepend(None),
        Some("prev".into()),
        vec![Update::Text(id.clone(), early), Update::Text(id, duplicate)],
    ));
    s.settle();
    assert_eq!(s.app.rooms[0].messages.len(), 4);
    s.find("16.03.2025");
    assert_eq!(s.app.rooms[0].earlier.as_deref(), Some("prev"));
}

#[test]
fn one_unlock_schedules_other_rooms_without_switching() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let a = s.app.rooms[0].id.clone().unwrap();
    let b = s.app.rooms[1].id.clone().unwrap();
    s.app.apply(Update::Undecrypted(a.clone(), "$a".into()));
    s.app.apply(Update::Undecrypted(b.clone(), "$b".into()));
    s.app.apply(Update::Recovered(Ok(true)));
    // Even rooms with a fully readable sync tail can have older missing sessions.
    let all: Vec<_> = s.app.rooms.iter().map(|r| r.id.clone().unwrap()).collect();
    for id in &all {
        s.settle();
        assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,false,_,true)) if &r==id));
        s.app.apply(Update::KeysChecked(id.clone(), true));
        s.app.apply(Update::KeysFinished(id.clone()));
    }
    s.settle();
    assert!(matches!(rx.try_recv(), Ok(Command::RefreshIndex)));
    assert!(rx.try_recv().is_err());
    assert_eq!(s.app.current, Some(0));
}

#[test]
fn closing_logout_dialog_preserves_session() {
    let mut s = Screen::new(900., 620.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.settle();
    s.left("Настройки");
    s.left("Выйти");
    s.find("Выйти из аккаунта?");
    s.left("Отмена");
    assert!(s.app.session.is_some() && !s.app.stopping && rx.try_recv().is_err());
    s.left("Настройки");
    s.left("Выйти");
    s.left("Выйти из аккаунта");
    assert!(matches!(rx.try_recv(), Ok(Command::Logout)));
}

#[test]
fn active_chat_paginates_during_restore_and_skips_empty_batches() {
    let mut s = Screen::new(1200., 900.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.rooms[1].loading = true;
    s.app.rooms[1].hydrating = true;
    s.app.rooms[0].at_start = false;
    s.app.rooms[0].prefill = true;
    s.app
        .apply(Update::PreviousBatch(id.clone(), "sync".into()));
    s.settle();
    assert!(matches!(rx.try_recv(),Ok(Command::History(_,Page::Prepend(Some(t)))) if t=="sync"));
    s.app.apply(Update::History(
        id.clone(),
        Page::Prepend(Some("sync".into())),
        Some("next".into()),
        vec![],
    ));
    s.settle();
    assert!(matches!(rx.try_recv(),Ok(Command::History(_,Page::Prepend(Some(t)))) if t=="next"));
    let mut older = s.app.rooms[0].messages[0].clone();
    older.id = "$older".into();
    s.app.apply(Update::History(
        id.clone(),
        Page::Prepend(Some("next".into())),
        None,
        vec![Update::Text(id, older)],
    ));
    s.settle();
    assert_eq!(s.app.rooms[0].messages[0].id, "$older");
    assert!(s.app.rooms[0].at_start && rx.try_recv().is_err());
}
#[test]
fn background_queue_drains_after_failure_in_one_of_23_chats() {
    let mut p = Preview::default();
    let (session, mut rx) = Session::fixture();
    p.session = Some(session);
    p.online = true;
    for n in 0..23 {
        let id = Id::try_from(format!("!r{n}:example.org")).unwrap();
        p.apply(Update::Room(id.clone(), format!("room {n}")));
        p.apply(Update::Quiet(id));
    }
    for n in 0..23 {
        p.request_visible_history();
        let Command::History(id, Page::Resume) = rx.try_recv().unwrap() else {
            panic!()
        };
        if n == 0 {
            p.apply(Update::HistoryFailed(id, "timeout"));
        } else {
            p.apply(Update::History(id, Page::Resume, None, vec![]));
        }
    }
    assert!(
        p.rooms
            .iter()
            .all(|r| !r.needs_restore(true) && !r.loading && !r.hydrating)
    );
}

#[test]
fn older_history_retries_when_channel_frees_and_stops_on_server_error() {
    let mut s = Screen::new(1200., 900.);
    let (session, mut rx) = Session::fixture();
    for _ in 0..8 {
        assert!(session.request(Command::RefreshIndex));
    }
    s.app.session = Some(session);
    s.app.online = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.rooms[0].at_start = false;
    s.app.rooms[0].prefill = true;
    s.settle();
    assert!(s.app.rooms[0].want_older);
    for _ in 0..8 {
        assert!(matches!(rx.try_recv(), Ok(Command::RefreshIndex)));
    }
    s.settle();
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::History(_, Page::Prepend(None)))
    ));
    s.app.apply(Update::HistoryFailed(id, "timeout"));
    s.settle();
    assert!(rx.try_recv().is_err());
    s.left("Загрузить раньше");
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::History(_, Page::Prepend(None)))
    ));
}

#[test]
fn recovery_identifies_the_active_account_and_cleans_pasted_key_only() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.me = "@alex:work.example.org".into();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.offer_recovery = true;
    s.settle();
    s.find("@alex:work.example.org");
    s.left("Ключ восстановления");
    s.settle();
    s.find("@alex:work.example.org");
    s.app.recovery = Zeroizing::new("\u{feff}test\u{200b} key\u{2060}".into());
    s.settle();
    s.left("Восстановить ключи");
    assert!(matches!(rx.try_recv(),Ok(Command::Recover(key)) if key.as_str()=="test key"));
    assert!(s.app.recovery.is_empty());
    s.app.apply(Update::Recovered(Err("recovery failed")));
    assert!(!s.app.unlocking && s.app.notice.has_error("recovery failed"));
}

#[test]
fn recovery_mode_switch_clears_the_previous_secret() {
    let mut s = Screen::new(1100., 760.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.settle();
    s.left("Восстановить");
    s.app.recovery = Zeroizing::new("temporary".into());
    s.click(
        pos2(
            s.bounds.center().x + 198.,
            s.find("Парольная фраза").center().y + 90.,
        ),
        PointerButton::Primary,
    );
    s.left("Парольная фраза");
    assert!(!s.app.reveal && s.app.recovery.is_empty());
    s.left("Ключ восстановления");
    s.app.recovery = Zeroizing::new("key with spaces".into());
    s.settle();
    s.left("Восстановить ключи");
    assert!(matches!(rx.try_recv(),Ok(Command::Recover(key)) if key.as_str()=="key with spaces"));
}

#[test]
fn backup_updates_only_requeue_incomplete_rooms() {
    let mut p = Preview::demo();
    p.apply(Update::BackupReady(true));
    for (i, room) in p.rooms.iter_mut().take(3).enumerate() {
        room.keys_checked = Some(i != 1);
        if i != 2 {
            room.missing.add(format!("$unknown{i}"), &room.messages);
        }
    }
    p.apply(Update::RetryKeys { changed: false });
    assert_eq!(p.rooms[0].keys_checked, Some(true));
    assert_eq!(p.rooms[1].keys_checked, None);
    p.apply(Update::RetryKeys { changed: true });
    assert_eq!(p.rooms[0].keys_checked, None);
    assert_eq!(p.rooms[2].keys_checked, Some(true));
    p.rooms[0].keys_checked = Some(true);
    let id = p.rooms[0].id.clone().unwrap();
    p.apply(Update::Resolved(id, "$unknown0".into(), None));
    p.apply(Update::RetryKeys { changed: true });
    assert_eq!(p.rooms[0].keys_checked, Some(true));
}

#[test]
fn room_key_dialog_requires_confirmation_and_clears_after_cancel() {
    let mut s = Screen::new(1100., 760.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.settings = true;
    s.settle();
    s.left("Экспорт ключей");
    s.find("Экспорт ключей комнат");
    s.left("Парольная фраза файла");
    s.frame(vec![Event::Text("demo phrase!".into())]);
    s.left("Экспортировать");
    assert!(rx.try_recv().is_err());
    s.left("Повторите парольную фразу");
    s.frame(vec![Event::Text("demo phrase!".into())]);
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains("demo phrase!")));
    s.left("Экспортировать");
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::KeyFile(key_file::Job::Export(..)))
    ));
    assert!(s.app.key_busy && s.app.key_dialog.is_none());
    s.app
        .apply(Update::KeyFile(Ok(key_file::Done::Exported(3))));
    s.settle();
    s.find("Экспортировано ключей — 3");
    s.app.notice.advance_time(std::time::Duration::from_secs(3));
    s.settle();
    assert!(s.app.notice.is_empty());
    s.app.settings = true;
    s.settle();
    s.left("Импорт ключей");
    s.find("Парольная фраза файла");
    s.left("Отмена");
    assert!(s.app.key_dialog.is_none() && !s.app.key_busy && rx.try_recv().is_err());
}

#[test]
fn reaction_chips_share_the_last_row_with_the_timestamp() {
    for (width, dark) in [(720., true), (1250., false)] {
        let mut s = Screen::new(width, 890.);
        let (session, _rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.app.appearance.dark = dark;
        let c = s.app.appearance.colors();
        let room = &mut s.app.rooms[0];
        room.direct = false;
        room.messages[0].body = "Собираемся завтра у главного входа в парк.".into();
        room.messages[1].body = "Да".into();
        room.reactions.insert(
            "$laugh".into(),
            ("$demo0".into(), "😂".into(), s.app.me.clone()),
        );
        for (i, key) in [
            "👍", "🔥", "😄", "🎉", "👏", "💯", "🙏", "🚀", "🎯", "🤝", "🤔", "🙃",
        ]
        .iter()
        .enumerate()
        {
            room.reactions.insert(
                format!("$r{i}"),
                ("$demo1".into(), key.to_string(), "Анна".into()),
            );
        }
        s.settle();
        for (time, fill, n) in [("10:38", c.received, 1), ("10:39", c.sent, 12)] {
            let stamp = s.find(time);
            let bubble = s
                .boxes
                .iter()
                .find(|(col, rect)| *col == fill && rect.contains(stamp.center()))
                .unwrap()
                .1;
            let chips: Vec<_> = s
                .text
                .iter()
                .filter(|(t, r)| t == "1" && bubble.contains(r.center()))
                .map(|(_, r)| {
                    s.boxes
                        .iter()
                        .filter(|(_, b)| {
                            b.contains(r.center()) && bubble.contains_rect(*b) && *b != bubble
                        })
                        .min_by(|a, b| a.1.width().total_cmp(&b.1.width()))
                        .expect("reaction count has a separate background")
                        .1
                })
                .collect();
            assert_eq!(chips.len(), n);
            let last = chips.last().unwrap();
            assert!((last.center().y - stamp.center().y).abs() < 3.);
            assert!(last.right() + 6. <= stamp.left());
            assert!(bubble.bottom() - last.bottom() <= 11.);
            for (i, chip) in chips.iter().enumerate() {
                assert!(chips[..i].iter().all(|other| !chip.intersects(*other)));
            }
            if n > 1 {
                assert!(last.top() > chips[0].bottom());
            }
        }
        s.left("10:38");
        s.find("Ответить");
    }
}

#[test]
fn bubbles_fit_the_contents_and_keep_timestamps_inside() {
    for dark in [false, true] {
        for width in [720., 1250., 1900.] {
            let mut s = Screen::new(width, 890.);
            s.app.appearance.dark = dark;
            let c = s.app.appearance.colors();
            let room = &mut s.app.rooms[0];
            room.messages[0].body = "Привет".into();
            room.messages[1].reply = Some("$demo0".into());
            room.messages[1].body = "Да".into();
            room.reactions
                .insert("$r".into(), ("$demo1".into(), "👍".into(), "Анна".into()));
            room.messages[2].body = "Файл · план.pdf".into();
            room.messages[2].media = Some(Box::new(network::Media {
                dimensions: None,
                waveform: Vec::new(),
                poster: None,
                name: "план.pdf".into(),
                kind: crate::network::MediaKind::File,
                duration: None,
                size: None,
                source: matrix_sdk::ruma::events::room::MediaSource::Plain(
                    "mxc://example.org/demo".into(),
                ),
            }));
            s.settle();
            for (name, time, fill) in [
                ("Привет", "10:38", c.received),
                ("Да", "10:39", c.sent),
                ("Файл · план.pdf", "10:46", c.received),
            ] {
                let stamp = s.find(time);
                let rect = s
                    .boxes
                    .iter()
                    .filter(|(color, r)| *color == fill && r.contains(stamp.center()))
                    .map(|(_, r)| r)
                    .min_by(|a, b| a.width().total_cmp(&b.width()))
                    .unwrap();
                assert!(
                    rect.contains_rect(stamp)
                        && rect.width() < 255.
                        && s.text.iter().any(|(t, b)| t == name
                            && rect.contains(b.center())
                            && !b.intersects(stamp)),
                    "{name} {rect:?} {stamp:?}"
                );
            }
        }
    }
}

#[test]
fn portrait_thumbnail_has_no_empty_wing_and_preserves_captions() {
    for dark in [false, true] {
        let mut s = Screen::new(1900., 900.);
        s.app.appearance.dark = dark;
        let fill = s.app.appearance.colors().sent;
        let room = &mut s.app.rooms[0];
        let msg = &mut room.messages[1];
        msg.media = Some(Box::new(network::Media {
            dimensions: None,
            waveform: Vec::new(),
            poster: None,
            source: matrix_sdk::ruma::events::room::MediaSource::Plain(
                "mxc://example.org/demo".into(),
            ),
            kind: crate::network::MediaKind::Image,
            duration: None,
            name: "image.png".into(),
            size: None,
        }));
        msg.body = "Изображение · image.png".into();
        s.app
            .media
            .test_thumbnail(&s.ctx, room.id.clone().unwrap(), msg.id.clone());
        s.settle();
        assert!(
            s.text
                .iter()
                .all(|(label, _)| !matches!(label.as_str(), "Открыть" | "Сохранить"))
        );
        let time = s.find("10:39");
        assert!(s.boxes.iter().any(|(c, r)| *c == fill
            && r.contains_rect(time)
            && r.height() >= 260.
            && r.width() <= 205.
            && r.right() > 1850.));
        assert!(
            s.text
                .iter()
                .all(|(label, _)| label != "Изображение · image.png")
        );
        s.app.rooms[0].messages[1].body = "Подпись к фото".into();
        s.settle();
        s.find("Подпись к фото");
    }
}

#[test]
fn empty_chat_refills_while_backup_is_slow_and_keeps_recovered_text_on_failure() {
    let mut p = Preview::demo();
    let id = p.rooms[0].id.clone().unwrap();
    let message = p.rooms[0].messages.remove(0);
    p.rooms[0].messages.clear();
    p.apply(Update::Undecrypted(id.clone(), message.id.clone()));
    p.apply(Update::Refill(
        id.clone(),
        None,
        vec![Update::Text(id.clone(), message)],
    ));
    assert!(p.rooms[0].loading && p.rooms[0].missing_count() == 0);
    p.apply(Update::KeysChecked(id.clone(), false));
    p.apply(Update::KeysFinished(id));
    assert_eq!(p.rooms[0].messages.len(), 1);
    assert!(!p.rooms[0].loading && !p.rooms[0].needs_restore(true));
}
#[test]
fn import_refills_empty_rooms_outside_retry_cache_without_server_backup() {
    let mut p = Preview::demo();
    let (session, mut rx) = Session::fixture();
    p.session = Some(session);
    p.online = true;
    let id = p.rooms[0].id.clone().unwrap();
    p.rooms[0].messages.clear();
    p.apply(Update::Undecrypted(id.clone(), "$event".into()));
    p.apply(Update::KeyFile(Ok(key_file::Done::Imported(2, 2))));
    p.request_visible_history();
    assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,true,_,false)) if r==id));
}

#[test]
fn sweep_handles_late_rooms_and_a_stalled_request_without_blocking_others() {
    let (session, mut rx) = Session::fixture();
    let mut p = Preview {
        session: Some(session),
        online: true,
        ..Default::default()
    };
    p.apply(Update::BackupReady(true));
    for n in 0..96 {
        let id = Id::try_from(format!("!r{n}:example.org")).unwrap();
        p.apply(Update::Room(id.clone(), format!("room {n}")));
        if n % 2 == 0 {
            p.apply(Update::Undecrypted(id, format!("$gap{n}")));
        }
    }
    p.current = Some(75);
    let stalled = p.rooms[75].id.clone().unwrap();
    p.request_visible_history();
    assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,true,_,true)) if r==stalled));
    let mut done = BTreeSet::new();
    for _ in 1..96 {
        p.request_visible_history();
        let Command::RoomKeys(id, true, _, true) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(done.insert(id.clone()));
        p.request_visible_history();
        assert!(rx.try_recv().is_err());
        p.apply(Update::KeysChecked(id.clone(), true));
        p.apply(Update::KeysFinished(id));
    }
    p.apply(Update::KeysChecked(stalled.clone(), false));
    p.apply(Update::KeysFinished(stalled.clone()));
    p.apply(Update::RetryKeys { changed: false });
    p.request_visible_history();
    assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(r,true,_,true)) if r==stalled));
    p.apply(Update::KeysChecked(stalled.clone(), true));
    p.apply(Update::KeysFinished(stalled));
    p.request_visible_history();
    assert!(matches!(rx.try_recv(), Ok(Command::RefreshIndex)));
    p.request_visible_history();
    assert!(rx.try_recv().is_err());
}

#[test]
fn refill_keeps_overlapping_gap_between_the_right_messages() {
    let s = Screen::new(900., 620.);
    let id = s.app.rooms[0].id.clone().unwrap();
    let mut room = Room::default();
    let mut last = s.app.rooms[0].messages[0].clone();
    last.id = "$last".into();
    let mut first = last.clone();
    first.id = "$first".into();
    room.missing.add("$gap".into(), &room.messages);
    room.messages.push(last.clone());
    room.load_page(
        Page::Resume,
        None,
        vec![
            Update::Text(id.clone(), first),
            Update::Undecrypted(id.clone(), "$gap".into()),
            Update::Text(id, last),
        ],
    );
    assert_eq!(room.missing.0, [("$gap".into(), 1)]);
    assert_eq!(room.messages.len(), 2);
}

#[test]
fn empty_tail_follows_advancing_pages_and_stops_on_a_cursor_cycle() {
    let mut room = Room {
        keys_checked: Some(true),
        ..Default::default()
    };
    room.load_page(Page::Resume, Some("0".into()), vec![]);
    for n in 0..8 {
        assert!(room.needs_restore(true));
        room.load_page(
            Page::Prepend(Some(n.to_string())),
            Some((n + 1).to_string()),
            vec![],
        );
    }
    room.load_page(Page::Prepend(Some("8".into())), Some("5".into()), vec![]);
    assert!(!room.needs_restore(true));
}

#[test]
fn restored_session_has_compact_header_and_accessible_controls() {
    for w in [720., 1000.] {
        let mut s = Screen::new(w, 660.);
        let (session, mut rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.app.backup_ready = true;
        s.settle();
        assert!(!s.text.iter().any(|(t, _)| t == "Выйти"));
        s.find("История");
        s.click(pos2(w - 33., 36.), PointerButton::Primary);
        assert!(!s.app.global);
        s.app.rooms[0].draft = "Тест".into();
        s.settle();
        s.click(pos2(w - 32., 628.), PointerButton::Primary);
        assert!(matches!(rx.try_recv(),Ok(Command::Send(_,msg)) if &*msg.body=="Тест"));
        s.left("Настройки");
        s.find("Выйти");
        s.left("Восстановить");
        assert!(s.app.recovery_open && !s.app.settings);
    }
}

#[test]
fn full_queue_keeps_draft_and_allows_logout_retry() {
    let mut s = Screen::new(900., 620.);
    let (session, mut rx) = Session::fixture();
    for _ in 0..8 {
        assert!(session.request(Command::Verify));
    }
    s.app.session = Some(session);
    s.app.online = true;
    s.app.rooms[0].id = Some("!chat:example.org".parse().unwrap());
    s.app.rooms[0].draft = "Черновик".into();
    s.app.send();
    assert_eq!(s.app.rooms[0].draft, "Черновик");
    assert!(s.app.rooms[0].outbox.is_empty() && !s.app.notice.is_empty());
    s.settle();
    s.left("Настройки");
    s.left("Выйти");
    s.left("Выйти из аккаунта");
    assert!(s.app.confirm_logout && !s.app.stopping && s.app.logout_blocked);
    for _ in 0..8 {
        assert!(matches!(rx.try_recv(), Ok(Command::Verify)));
    }
    s.left("Выйти из аккаунта");
    assert!(s.app.stopping && matches!(rx.try_recv(), Ok(Command::Logout)));
}

#[test]
fn startup_waits_for_sync_before_showing_the_account_and_rooms() {
    for (width, height, dark) in [(720., 480., false), (1000., 700., true)] {
        let mut s = Screen::new(width, height);
        let (session, _rx) = Session::fixture();
        s.app = Preview {
            session: Some(session),
            ..Default::default()
        };
        s.app.appearance.dark = dark;
        s.settle();
        s.find("Подключаемся к Matrix…");
        s.app.resume_pending = true;
        s.settle();
        s.find("Открываем сохранённый сеанс…");
        s.app.apply(Update::Identity(
            "@test:example.org".into(),
            "DEVICE".into(),
        ));
        s.app.apply(Update::Room(
            "!room:example.org".parse().unwrap(),
            "Комната".into(),
        ));
        s.settle();
        let label = s.find("Синхронизируем чаты…");
        assert!((label.center().x - width / 2.).abs() < 4.);
        assert!(s.bounds.contains_rect(s.find("Настройки")));
        assert!(s.find("TMTX").bottom() < label.top());
        for hidden in [
            "Выйти",
            "Проверить устройство",
            "Восстановить",
            "@test:example.org",
            "Комната",
        ] {
            assert!(!s.text.iter().any(|(t, _)| t == hidden));
        }
        s.app.apply(Update::Online(true));
        s.settle();
        s.find("Комната");
        assert!(s.app.current.is_none());
        s.find("Восстановить");
        assert!(!s.text.iter().any(|(t, _)| t == "Синхронизируем чаты…"));
    }
}

#[test]
fn offline_and_empty_sessions_keep_settings_and_account_access() {
    let mut s = Screen::new(900., 620.);
    let (session, _rx) = Session::fixture();
    s.app = Preview {
        session: Some(session),
        ..Default::default()
    };
    s.app.apply(Update::Identity(
        "@test:example.org".into(),
        "DEVICE".into(),
    ));
    s.app.apply(Update::Online(false));
    s.settle();
    s.find("Нет связи. Повторяем подключение…");
    s.left("Настройки");
    s.find("Выйти");
    s.app.settings = false;
    s.app.apply(Update::Online(true));
    s.settle();
    s.find("Нет доступных зашифрованных комнат");
    s.left("Настройки");
    s.left("Восстановить");
    assert!(s.app.recovery_open);
}

#[test]
fn full_download_continues_through_empty_pages_and_preserves_position() {
    let mut s = Screen::new(1150., 740.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let r = &mut s.app.rooms[0];
    r.keys_checked = Some(true);
    r.at_start = false;
    r.earlier = Some("0".into());
    let id = r.id.clone().unwrap();
    let mut m = r.messages[0].clone();
    let mut msg = |i: usize| {
        m.id = format!("$m{i}");
        m.body = format!("Строка {i}").into();
        m.clone()
    };
    r.messages = (10000..20000).map(&mut msg).collect();
    s.settle();
    s.find("Строка 19999");
    assert!(
        s.text
            .iter()
            .filter(|(t, _)| t.starts_with("Строка "))
            .count()
            < 60
    );
    s.left("Вся история");
    s.left("Пауза");
    assert!(matches!(rx.try_recv(),Ok(Command::History(_,Page::Prepend(Some(t)))) if t=="0"));
    s.app.apply(Update::History(
        id.clone(),
        Page::Prepend(Some("0".into())),
        Some("1".into()),
        vec![],
    ));
    s.settle();
    assert!(rx.try_recv().is_err());
    s.left("Продолжить");
    for i in 1..=6 {
        assert!(
            matches!(rx.try_recv(),Ok(Command::History(_,Page::Prepend(Some(t)))) if t==i.to_string())
        );
        s.app.apply(Update::History(
            id.clone(),
            Page::Prepend(Some(i.to_string())),
            Some((i + 1).to_string()),
            vec![],
        ));
        s.settle();
    }
    s.ctx
        .memory_mut(|mem| mem.data.insert_temp("jump".into(), 1500usize));
    s.settle();
    let y = s.find("Строка 11500").center().y;
    assert!((90. ..690.).contains(&y), "{y}");
    assert!(matches!(rx.try_recv(),Ok(Command::History(_,Page::Prepend(Some(t)))) if t=="7"));
    s.app.apply(Update::History(
        id.clone(),
        Page::Prepend(Some("7".into())),
        None,
        (9900..=10000)
            .map(|i| Update::Text(id.clone(), msg(i)))
            .collect(),
    ));
    s.settle();
    let r = &s.app.rooms[0];
    assert!(r.at_start && !r.downloading() && r.archive.is_none() && rx.try_recv().is_err());
    assert_eq!(r.messages.len(), 10100);
    let after = s.find("Строка 11500").center().y;
    assert!((after - y).abs() < 2., "before {y}, after {after}");
    s.left("К началу");
    s.find("Строка 9900");
    let button = s.jump_button().unwrap();
    s.click(button.center(), PointerButton::Primary);
    s.find("Строка 19999");
}

#[test]
fn full_download_retries_same_cursor_after_cycle_or_failure() {
    let mut r = Room::default();
    r.start_download();
    r.load_page(Page::Prepend(None), Some("a".into()), vec![]);
    r.load_page(Page::Prepend(Some("a".into())), Some("b".into()), vec![]);
    r.load_page(Page::Prepend(Some("b".into())), Some("a".into()), vec![]);
    assert!(!r.at_start && !r.downloading());
    assert_eq!(r.earlier.as_deref(), Some("b"));
    r.start_download();
    assert!(r.downloading());
    r.load_page(Page::Prepend(Some("b".into())), None, vec![]);
    assert!(r.at_start && !r.downloading());
}

#[test]
fn new_chat_and_room_wait_for_confirmation() {
    use network::create::Start;
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.settle();
    s.click(pos2(345., 27.), PointerButton::Primary);
    s.find("Новый чат");
    s.frame(vec![Event::Text("@bob:example.org".into())]);
    s.settle();
    s.left("bob");
    s.find("Начать чат");
    assert!(rx.try_recv().is_err());
    s.left("Назад");
    s.left("Создать комнату");
    s.find("Участники комнаты");
    s.left("Далее");
    s.left("Название комнаты");
    s.frame(vec![Event::Text("Пример".into())]);
    s.settle();
    s.left("Далее");
    s.left("Открытая");
    s.find("Показывать в каталоге сервера");
    s.left("По приглашению");
    assert!(rx.try_recv().is_err());
    s.left("Создать");
    assert!(
        matches!(rx.try_recv(),Ok(Command::Start(Start::Group(g))) if g.name=="Пример" && !g.public && !g.listed && g.invite.is_empty())
    );
}

#[test]
fn photo_gallery_zoom_save_and_close_while_switching() {
    for dark in [false, true] {
        let mut s = Screen::new(1000., 700.);
        let (session, mut rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.online = true;
        s.app.backup_ready = true;
        s.app.appearance.dark = dark;
        let r = &mut s.app.rooms[0];
        let id = r.id.clone().unwrap();
        for m in &mut r.messages {
            m.media = Some(Box::new(network::Media {
                dimensions: None,
                waveform: Vec::new(),
                poster: None,
                name: "test.png".into(),
                kind: crate::network::MediaKind::Image,
                duration: None,
                size: None,
                source: matrix_sdk::ruma::events::room::MediaSource::Plain(
                    "mxc://example.org/demo".into(),
                ),
            }));
        }
        s.app.media.test_viewer(&s.ctx, id.clone(), "$demo1".into());
        s.settle();
        s.find("2 из 3");
        s.click(pos2(563., 669.), PointerButton::Primary);
        s.find("125%");
        s.click(pos2(500., 669.), PointerButton::Primary);
        s.find("100%");
        s.click(pos2(968., 350.), PointerButton::Primary);
        assert!(
            matches!(rx.try_recv(),Ok(Command::Job(_,network::Job::Download(e,_))) if e=="$demo2")
        );
        s.click(pos2(968., 32.), PointerButton::Primary);
        s.app.media.data(id.clone(), "$demo2".into(), vec![]);
        s.settle();
        assert!(!s.app.media.viewing() && !s.app.media.busy());
        s.app.media.test_viewer(&s.ctx, id, "$demo1".into());
        s.settle();
        s.click(pos2(876., 32.), PointerButton::Primary);
        s.find("Сохранить файл");
        assert!(!s.app.media.viewing());
    }
}

#[test]
fn expanded_reactions_and_details_fit_small_window() {
    let mut s = Screen::new(720., 480.);
    let (session, _rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.app.rooms[0].rights.own = true;
    s.app.rooms[0].rights.pin = true;
    s.settle();
    s.right("Мне нравится бирюзовый. А тебе?");
    let r = s.find("Ответить");
    s.click(
        pos2(r.left() - 24. + 7. * 34., r.center().y - 45.),
        PointerButton::Primary,
    );
    let details = s.find("Прочтения и реакции");
    assert!(s.bounds.contains_rect(details));
    assert!(!s.text.iter().any(|(t, _)| t == "Нравится"));
    s.left("Прочтения и реакции");
    s.left("Назад");
    s.find("Ответить");
}

#[test]
fn fresh_login_offers_recovery_before_sync_once() {
    for dark in [true, false] {
        let mut s = Screen::new(720., 480.);
        let (session, mut commands) = Session::fixture();
        s.app.session = Some(session);
        s.app.appearance.dark = dark;
        s.app.apply(Update::OfferRecovery);
        s.settle();
        for label in [
            "Подтвердите устройство",
            "Использовать другое устройство",
            "Ключ восстановления",
            "Парольная фраза",
            "Позже",
        ] {
            assert!(s.bounds.contains_rect(s.find(label)));
        }
        s.left("Позже");
        s.app.apply(Update::Online(true));
        s.app.apply(Update::BackupReady(false));
        s.settle();
        assert!(!s.app.offer_recovery && !s.app.recovery_open);
        s.app.apply(Update::OfferRecovery);
        s.settle();
        s.left("Парольная фраза");
        assert!(s.app.recovery_open && s.app.phrase && !s.app.offer_recovery);
        assert!(
            s.bounds
                .contains_rect(s.find("Подтвердить с другого устройства"))
        );
        s.left("Отмена");
        s.app.apply(Update::OfferRecovery);
        s.settle();
        s.left("Использовать другое устройство");
        assert!(matches!(commands.try_recv(), Ok(Command::Verify)));
        assert!(commands.try_recv().is_err());
        s.app.apply(Update::BackupReady(true));
        s.app.apply(Update::OfferRecovery);
        assert!(!s.app.offer_recovery);
    }
}

#[test]
fn verification_dismissal_cancels_without_moving_chat() {
    let mut s = Screen::new(1000., 700.);
    let (session, _) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.settle();
    let header = s.find("Сквозное шифрование");
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    s.app.apply(Update::Verification(verification::Dialog {
        stage: verification::Stage::Invite("DEVICE".into()),
        answer: Some(tx),
    }));
    s.settle();
    let title = s.find("Проверка устройства");
    s.click(pos2(746., title.center().y), PointerButton::Primary);
    assert!(matches!(rx.try_recv(), Ok(verification::Answer::Cancel)));
    s.app.rooms[0].sweep = true;
    s.app.apply(Update::Verification(verification::Dialog {
        stage: verification::Stage::Finished("Проверка отменена."),
        answer: None,
    }));
    s.settle();
    assert_eq!(s.find("Сквозное шифрование"), header);
    s.find("Проверка отменена.");
    s.app.notice.advance_time(std::time::Duration::from_secs(3));
    s.settle();
    assert!(s.app.notice.is_empty());
}

#[test]
fn sender_forward_and_confirmed_mention_are_distinct() {
    let mut s = Screen::new(1000., 700.);
    let room = &mut s.app.rooms[0];
    room.direct = false;
    for (who, name) in [("@a:example.org", "Анна"), ("@b:example.org", "Борис")] {
        room.members.insert(
            who.into(),
            avatars::Member {
                joined: true,
                name: name.into(),
                photo: None,
            },
        );
    }
    room.messages[0].sender = "@b:example.org".into();
    room.messages[0].body = "Переслано от @a:example.org\nПлан недели".into();
    room.messages[2].body = "Анна: посмотри".into();
    assert!(
        room.addressed(&room.messages[2], &room.messages[2].body)
            .0
            .is_none()
    );
    room.messages[2].mentions.push("@a:example.org".into());
    s.settle();
    assert!(s.find("Борис").top() < s.find("Переслано · Анна").top());
    s.find("План недели");
    s.find("Кому · Анна");
    s.find("посмотри");
}

#[test]
fn additional_themes_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("appearance");
    let mut s = Screen::new(720., 480.);
    s.app.config = Some(path.clone());
    s.left("Настройки");
    for theme in ["Светлая", "Тёмная"] {
        s.left(theme);
        for (i, name) in [(3, "Океан"), (4, "Сакура"), (5, "Лес")] {
            assert!(s.bounds.contains_rect(s.find(name)));
            s.left(name);
            assert_eq!(s.app.appearance.palette, i);
            assert_eq!(appearance::Appearance::load(&path), Some(s.app.appearance));
        }
    }
}

#[test]
fn call_menu_keeps_classic_in_dms_and_requires_consent() {
    use calls::{Action, Status};
    let mut s = Screen::new(720., 480.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.rooms[0].peer = Some("@anna:example.org".into());
    s.settle();
    s.click(pos2(647., 36.), PointerButton::Primary);
    s.find("MatrixRTC");
    s.find("Element Classic");
    assert!(rx.try_recv().is_err());
    s.left("Аудиозвонок");
    assert!(matches!(rx.try_recv(),Ok(Command::Call(Action::Classic(room,false))) if room==id));
    s.app.apply(Update::Call(Status::Incoming(
        id.clone(),
        "call-1".into(),
        true,
    )));
    s.settle();
    assert!(rx.try_recv().is_err());
    s.left("Ответить голосом");
    assert!(
        matches!(rx.try_recv(),Ok(Command::Call(Action::Answer(room,key,false))) if room==id && key=="call-1")
    );
    s.app.apply(Update::Call(Status::Done("Звонок завершён.")));
    s.app.current = Some(1);
    s.settle();
    s.click(pos2(647., 36.), PointerButton::Primary);
    s.find("MatrixRTC");
    assert!(!s.text.iter().any(|(s, _)| s == "Element Classic"));
    s.left("Начать звонок");
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::Call(Action::Rtc(_, options))) if !options.voice && !options.answering
    ));
}

#[test]
fn rtc_ring_offers_only_rtc_and_declines_the_correct_notification() {
    let mut s = Screen::new(720., 480.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.rooms[0].peer = Some("@anna:example.org".into());
    let event = matrix_sdk::ruma::EventId::parse("$ring").unwrap();
    s.app.apply(Update::Call(calls::Status::Ring(
        id.clone(),
        event.clone(),
        tokio::time::Instant::now() + std::time::Duration::from_secs(30),
    )));
    s.settle();
    s.find("Входящий звонок");
    assert!(!s.text.iter().any(|(s, _)| s == "Element Classic"));
    s.left("Отклонить");
    assert!(
        matches!(rx.try_recv(),Ok(Command::Call(calls::Action::DeclineRtc(room,key))) if room==id && key==event)
    );
}

#[test]
fn no_auto_selection_on_sync_search_or_removal() {
    for dark in [false, true] {
        let mut s = Screen::new(1080., 720.);
        s.app = Preview::demo();
        s.app.appearance.dark = dark;
        let old = s.app.rooms[0].id.clone().unwrap();
        let other = s.app.rooms[1].id.clone().unwrap();
        s.app.rooms[0].draft = "Скрытый черновик".into();
        s.app.apply(Update::Online(true));
        s.settle();
        assert_eq!(s.app.current, None);
        s.find("Анна");
        assert!(!s.text.iter().any(|(t, _)| matches!(
            t.as_str(),
            "Скрытый черновик"
                | "Какой значок лучше видно в трее?"
                | "История"
                | "Вся история"
        )));
        s.app.send();
        assert_eq!(s.app.rooms[0].draft, "Скрытый черновик");
        s.left("Комнаты");
        assert_eq!(s.app.current, None);
        s.left("Все");
        s.app.query = "Дизайн".into();
        s.settle();
        assert_eq!(s.app.current, None);
        s.left("Дизайн TMTX");
        assert_eq!(s.app.current, Some(1));
        s.app.release_graphics();
        s.app.apply(Update::Left(old));
        s.settle();
        assert_eq!(s.app.current, Some(0));
        s.find("Сообщение");
        s.app.apply(Update::Left(other));
        s.settle();
        assert_eq!(s.app.current, None);
        assert!(s.app.global);
        s.left("Скину вечером");
        assert_eq!(s.app.current, Some(0));
    }
}

#[test]
fn multiline_paste_preserves_breaks_and_enter_sends_once() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.settle();
    s.left("Сообщение");
    s.frame(vec![Event::Paste("123123123\r\n125234\n1243243355".into())]);
    s.settle();
    let body = "123123123\n125234\n1243243355";
    assert_eq!(s.app.rooms[0].draft, body);
    assert!(s.find(body).height() > 40.);
    let enter = |modifiers| Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    s.frame(vec![enter(Modifiers::SHIFT)]);
    s.frame(vec![Event::Paste("\r  конец 🤝\n".into())]);
    assert!(rx.try_recv().is_err());
    let expected = format!("{body}\n\n  конец 🤝\n");
    assert_eq!(s.app.rooms[0].draft, expected);
    s.frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    }]);
    s.frame(vec![enter(Modifiers::NONE)]);
    assert!(
        matches!(rx.try_recv(),Ok(Command::Send(_,msg)) if msg.reply.is_none() && *msg.body==expected)
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn telegram_selection_and_hidden_spoilers() {
    let mut s = Screen::new(1080., 720.);
    s.left("Сообщение");
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    s.frame(vec![Event::Paste("Привет 👋".into())]);
    s.frame(vec![key(egui::Key::A)]);
    s.frame(vec![key(egui::Key::B)]);
    assert_eq!(&s.app.rooms[0].draft, "**Привет 👋**");
    s.app.rooms[0].draft = "||тайна||".into();
    s.app.send();
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains("тайна")));
    s.left("••••••");
    s.find("тайна");
    s.left("тайна");
    s.find("••••••");
}

#[test]
fn media_players_keep_captions_and_do_not_duplicate_names() {
    for dark in [false, true] {
        for kind in [network::MediaKind::Audio, network::MediaKind::Video] {
            for w in [720., 1200.] {
                let mut s = Screen::new(w, 850.);
                s.app.appearance.dark = dark;
                let msg = &mut s.app.rooms[0].messages[2];
                msg.media = Some(Box::new(network::Media {
                    dimensions: None,
                    waveform: Vec::new(),
                    poster: None,
                    name: "clip".into(),
                    kind,
                    duration: Some(std::time::Duration::from_secs(77)),
                    size: Some(4096),
                    source: matrix_sdk::ruma::events::room::MediaSource::Plain(
                        "mxc://example.org/demo".into(),
                    ),
                }));
                msg.body = format!("{} · clip", kind.label()).into();
                s.settle();
                let title = s.find("clip");
                assert!(s.bounds.contains_rect(title));
                assert!(
                    !s.text
                        .iter()
                        .any(|(t, r)| r.left() > 425. && t.ends_with(" · clip"))
                );
                if w > 1000. {
                    let time = "0:00 / 1:17";
                    assert!(s.find(time).top() > title.bottom());
                }
                s.app.rooms[0].messages[2].body = "Описание".into();
                s.settle();
                assert!(s.find("Описание").bottom() < s.find("clip").top());
            }
        }
    }
}

#[test]
fn error_stays_until_dismissed_even_after_a_successful_action() {
    let mut s = Screen::new(1000., 700.);
    let (session, _rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.apply(Update::ActionDone(id.clone(), Ok(None)));
    assert!(s.app.notice.is_empty());
    s.app.apply(Update::Error("Ошибка отправки отметки"));
    s.app.apply(Update::ActionDone(
        id,
        Ok(Some("Сообщение закреплено".into())),
    ));
    s.settle();
    s.find("Сообщение закреплено");
    s.find("Ошибка отправки отметки");
    s.app.notice.advance_time(std::time::Duration::from_secs(3));
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t == "Сообщение закреплено"));
    let r = s.find("Ошибка отправки отметки");
    s.click(r.right_center() + vec2(22., 0.), PointerButton::Primary);
    s.settle();
    assert!(s.app.notice.is_empty());
}

#[test]
fn private_read_waits_for_visible_tail_and_preserves_a_newer_notification() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.apply(Update::Flags(id.clone(), true, 6));
    s.app.settings = true;
    s.settle();
    assert!(s.app.read_candidate.is_none());
    s.app.settings = false;
    s.settle();
    assert!(s.app.read_candidate.is_some());
    s.app.mark_visible_read(&s.ctx, false);
    assert!(s.app.read_candidate.is_none());
    assert!(rx.try_recv().is_err());
    s.settle();
    s.app.read_candidate.as_mut().unwrap().2 = 0.;
    s.settle();
    assert!(matches!(rx.try_recv(),Ok(Command::Read(_,e,ReadMode::Automatic)) if e=="$demo2"));
    assert!(rx.try_recv().is_err());
    let mut next = s.app.rooms[0].messages.last().unwrap().clone();
    next.id = "$new".into();
    s.app.apply(Update::Text(id.clone(), next));
    s.app.apply(Update::Flags(id.clone(), true, 1));
    s.app.apply(Update::Receipt(
        id.clone(),
        "$demo2".into(),
        ReadMode::Automatic,
        true,
    ));
    assert_eq!(s.app.rooms[0].unread, 1);
    s.settle();
    s.app.read_candidate.as_mut().unwrap().2 = 0.;
    s.settle();
    assert!(matches!(rx.try_recv(),Ok(Command::Read(_,e,ReadMode::Automatic)) if e=="$new"));
    s.app.apply(Update::Receipt(
        id.clone(),
        "$new".into(),
        ReadMode::Automatic,
        false,
    ));
    assert_eq!(s.app.rooms[0].unread, 1);
    s.app.apply(Update::Receipt(
        id.clone(),
        "$new".into(),
        ReadMode::Private,
        true,
    ));
    assert_eq!(s.app.rooms[0].unread, 0);
    s.app.apply(Update::Flags(id.clone(), true, 1));
    assert_eq!(s.app.rooms[0].unread, 0);
    s.app
        .apply(Update::Undecrypted(id.clone(), "$locked".into()));
    s.app.apply(Update::Flags(id, true, 2));
    assert_eq!(s.app.rooms[0].unread, 2);
    assert!(s.app.rooms[0].readable_tail().is_none());
}

#[test]
fn offline_enter_keeps_focus_and_matches_identical_messages_by_transaction() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.backup_ready = true;
    s.app.apply(Update::Online(true));
    s.app.apply(Update::Online(false));
    s.settle();
    s.left("Сообщение");
    let id = s.app.rooms[0].id.clone().unwrap();
    s.app.rooms[0].reply = Some("$demo2".into());
    let mut txns = vec![];
    for i in 0..2 {
        s.frame(vec![Event::Text("Повтор".into())]);
        for pressed in [true, false] {
            s.frame(vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        let Command::Send(_, msg) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(msg.reply.as_deref(), (i == 0).then_some("$demo2"));
        let r = &s.app.rooms[0];
        assert!(r.draft.is_empty() && r.reply.is_none());
        assert_eq!(r.readable_tail(), Some("$demo2"));
        assert_eq!(r.outbox.len(), i + 1);
        assert_eq!(r.delivery(r.messages.len() + i, None), Delivery::Waiting);
        txns.push(msg.id);
        s.settle();
        s.find("Повтор");
    }
    assert_ne!(txns[0], txns[1]);
    for (i, temp) in txns.into_iter().enumerate() {
        s.app
            .apply(Update::Queued(id.clone(), temp, format!("txn{i}")));
    }
    s.app.rooms[0].draft = "Следующий текст".into();
    s.app.rooms[0].reply = Some("$demo1".into());
    s.app.apply(Update::Online(true));
    for i in 0..2 {
        let event = format!("$sent{i}");
        let mut echo = s.app.rooms[0].outbox[0].clone();
        echo.id = event.clone();
        if i == 0 {
            s.app.apply(Update::Text(id.clone(), echo.clone()));
        }
        s.app
            .apply(Update::Sent(id.clone(), format!("txn{i}"), event.clone()));
        s.app.apply(Update::Text(id.clone(), echo));
        s.app
            .apply(Update::Sent(id.clone(), format!("txn{i}"), event));
    }
    let r = &s.app.rooms[0];
    assert!(r.outbox.is_empty());
    assert_eq!(r.messages.len(), 5);
    assert_eq!(r.draft, "Следующий текст");
    assert_eq!(r.reply.as_deref(), Some("$demo1"));
    assert_eq!(r.delivery(4, r.latest_read(&s.app.me)), Delivery::Sent);
}

#[test]
fn one_other_public_reader_is_enough_in_direct_and_group_chats() {
    for direct in [true, false] {
        let mut app = Preview::demo();
        let id = app.rooms[0].id.clone().unwrap();
        app.rooms[0].direct = direct;
        app.rooms[0].messages[2].sender = app.me.clone();
        app.apply(Update::Reader(id.clone(), app.me.clone(), "$demo2".into()));
        let status = |app: &Preview, i| {
            let room = &app.rooms[0];
            room.delivery(i, room.latest_read(&app.me))
        };
        assert_eq!(status(&app, 1), Delivery::Sent);
        app.apply(Update::Reader(id.clone(), "A".into(), "$demo1".into()));
        assert_eq!(status(&app, 1), Delivery::Read);
        assert_eq!(status(&app, 2), Delivery::Sent);
        app.apply(Update::Reader(id.clone(), "A".into(), "$reaction".into()));
        assert_eq!(status(&app, 1), Delivery::Read);
        assert_eq!(app.rooms[0].read_by(1), ["A"]);
        app.apply(Update::Reader(
            id,
            if direct { "A" } else { "B" }.into(),
            "$demo2".into(),
        ));
        assert_eq!(status(&app, 2), Delivery::Read);
        assert_eq!(status(&app, 3), Delivery::Waiting);
    }
}

#[test]
fn restored_queue_handles_errors_without_touching_new_draft() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    let id = s.app.rooms[0].id.clone().unwrap();
    let mut msg = s.app.rooms[0].messages[1].clone();
    msg.id = "txn".into();
    s.app.rooms[0].draft = "Новый текст".into();
    for _ in 0..2 {
        s.app.apply(Update::Restored(id.clone(), msg.clone(), true));
    }
    assert_eq!(s.app.rooms[0].outbox.len(), 1);
    s.settle();
    s.left("Повторить");
    assert!(matches!(rx.try_recv(),Ok(Command::ResolveSend(_,txn,false)) if txn=="txn"));
    s.app.apply(Update::Retrying(id.clone(), msg.id.clone()));
    assert!(s.app.rooms[0].failed.is_empty());
    s.app.apply(Update::Failed(id.clone(), msg.id.clone()));
    s.settle();
    s.left("Убрать из очереди");
    assert!(matches!(rx.try_recv(),Ok(Command::ResolveSend(_,txn,true)) if txn=="txn"));
    s.app.apply(Update::Discarded(id, msg.id));
    assert!(s.app.rooms[0].outbox.is_empty());
    assert_eq!(s.app.rooms[0].draft, "Новый текст");
}

#[test]
fn public_reads_only_mark_visible_incoming_events_and_reset_on_logout() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.apply(Update::Online(true));
    s.app.backup_ready = true;
    assert!(!s.app.share_reads);
    let id = s.app.rooms[0].id.clone().unwrap();
    let mut msg = s.app.rooms[0].messages[2].clone();
    s.app.apply(Update::ShareReads(true));
    msg.id = "$muted".into();
    s.app.apply(Update::Text(id.clone(), msg));
    s.app.mark_visible_read(&s.ctx, false);
    assert!(rx.try_recv().is_err());
    s.settle();
    s.app.read_candidate.as_mut().unwrap().2 = 0.;
    s.settle();
    assert!(
        matches!(rx.try_recv(),Ok(Command::Read(_,e,ReadMode::AutomaticPublic)) if e=="$muted")
    );
    s.app.apply(Update::Receipt(
        id,
        "$muted".into(),
        ReadMode::AutomaticPublic,
        true,
    ));
    s.settle();
    assert!(!s.app.rooms[0].read_pending && s.app.read_candidate.is_none());
    s.app.apply(Update::End("logout"));
    assert!(!s.app.share_reads);
}

#[test]
fn timeline_scrollbar_clears_outgoing_avatars_even_on_hover() {
    for (width, count) in [(720., 30), (1360., 500)] {
        let mut s = Screen::new(width, 600.);
        let (session, _rx) = Session::fixture();
        s.app.session = Some(session);
        s.app.apply(Update::Online(true));
        let room = &mut s.app.rooms[0];
        let sample = room.messages[1].clone();
        room.messages = (0..count)
            .map(|i| Message {
                id: format!("$out{i}"),
                ..sample.clone()
            })
            .collect();
        s.settle();
        let avatar = s.find("В").center().x;
        s.frame(vec![Event::PointerMoved(pos2(width - 6., 300.))]);
        for _ in 0..15 {
            s.frame(vec![]);
        }
        let bar = s
            .boxes
            .iter()
            .map(|(_, rect)| *rect)
            .find(|r| r.right() > width - 24. && r.width() <= 12. && r.height() > 300.)
            .expect("timeline scrollbar");
        assert!(bar.width() >= 9., "scrollbar did not expand: {bar:?}");
        assert_eq!(s.find("В").center().x, avatar);
        assert!(
            bar.left() >= avatar + 19. + 3.,
            "avatar at {avatar}, bar {bar:?}"
        );
    }
}

#[test]
fn offline_local_echo_is_visible_at_the_end_of_a_virtualized_timeline() {
    let mut s = Screen::new(900., 620.);
    let (session, _rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.apply(Update::Online(true));
    s.app.apply(Update::Online(false));
    let r = &mut s.app.rooms[0];
    let sample = r.messages[0].clone();
    r.messages = (0..500)
        .map(|i| Message {
            id: format!("$history{i}"),
            ..sample.clone()
        })
        .collect();
    s.settle();
    s.ctx
        .memory_mut(|m| m.data.insert_temp("jump".into(), 1usize));
    s.settle();
    s.app.rooms[0].draft = "Сообщение без сети".into();
    s.app.send();
    s.settle();
    let bubble = s.find("Сообщение без сети");
    assert!(
        s.bounds.contains_rect(bubble) && bubble.bottom() < 560.,
        "{bubble:?}"
    );
    assert_eq!(s.app.rooms[0].messages.len(), 500);
}

#[test]
fn queued_media_can_be_cancelled_before_any_remote_event_exists() {
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.apply(Update::Online(true));
    s.app.apply(Update::Online(false));
    let id = s.app.rooms[0].id.clone().unwrap();
    let mut msg = s.app.rooms[0].messages[1].clone();
    msg.id = "file-txn".into();
    msg.body = "Видео · clip.webm".into();
    msg.media = Some(Box::new(network::Media {
        dimensions: None,
        waveform: Vec::new(),
        poster: None,
        name: "clip.webm".into(),
        kind: network::MediaKind::Video,
        duration: None,
        size: Some(4096),
        source: matrix_sdk::ruma::events::room::MediaSource::Plain("mxc://local/clip".into()),
    }));
    s.app
        .apply(Update::Restored(id.clone(), msg.clone(), false));
    s.app
        .apply(Update::FileProgress(id.clone(), msg.id.clone(), 36));
    s.settle();
    s.find("36 %");
    s.find("Видео · clip.webm");
    assert!(rx.try_recv().is_err());
    s.left("Отменить");
    assert!(matches!(rx.try_recv(),Ok(Command::ResolveSend(_,txn,true)) if txn==msg.id));
    s.app.apply(Update::Discarded(id, msg.id));
    s.settle();
    let r = &s.app.rooms[0];
    assert!(r.outbox.is_empty() && r.upload_progress.is_empty());
    assert_eq!(r.readable_tail(), Some("$demo2"));
}

#[test]
fn wayland_empty_preedit_allows_return_but_composition_owns_it() {
    use egui::{ImeEvent::*, Key};
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.settle();
    s.left("Сообщение");
    let enter = |pressed, modifiers| Event::Key {
        key: Key::Enter,
        physical_key: Some(Key::Enter),
        pressed,
        repeat: false,
        modifiers,
    };
    let press = || enter(true, Modifiers::NONE);
    let release = || enter(false, Modifiers::NONE);
    s.frame(vec![
        Event::Text("Привет".into()),
        Event::Ime(Disabled),
        press(),
        release(),
    ]);
    assert!(matches!(rx.try_recv(), Ok(Command::Send(_,msg)) if &*msg.body=="Привет"));
    s.frame(vec![
        Event::Text("First".into()),
        Event::Ime(Disabled),
        enter(true, Modifiers::SHIFT),
        release(),
    ]);
    assert_eq!(s.app.rooms[0].draft, "First\n");
    s.frame(vec![Event::Ime(Enabled), Event::Ime(Preedit("ni".into()))]);
    s.frame(vec![press(), release()]);
    assert!(rx.try_recv().is_err());
    s.frame(vec![
        Event::Ime(Commit("你".into())),
        Event::Ime(Disabled),
        press(),
        release(),
    ]);
    assert!(rx.try_recv().is_err());
    s.frame(vec![
        press(),
        Event::Ime(Preedit(String::new())),
        Event::Ime(Disabled),
        release(),
    ]);
    assert!(matches!(rx.try_recv(), Ok(Command::Send(_,msg)) if msg.body.ends_with("你")));
    assert!(rx.try_recv().is_err());
}

#[test]
fn language_picker_on_login_and_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Screen::new(720., 480.);
    s.app = Preview {
        config: Some(dir.path().join("appearance")),
        user: "sample".into(),
        ..Default::default()
    };
    s.settle();
    s.left("Русский");
    s.left("English");
    s.find("Sign in to TMTX");
    assert_eq!(s.app.user, "sample");
    s.left("Settings");
    s.left("Language");
    for label in [
        "Speech recognition",
        "TinyASR · 37.4 MiB",
        "Russian and English",
    ] {
        assert!(s.bounds.contains_rect(s.find(label)));
    }
    for (name, title, code) in [
        ("Deutsch", "Sprache", "de"),
        ("Español", "Idioma", "es"),
        ("Français", "Langue", "fr"),
        ("Русский", "Язык", "ru"),
    ] {
        s.left(name);
        s.find(title);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("language"))
                .unwrap()
                .trim(),
            code
        );
    }
    s.left("Готово");
    s.find("Вход в TMTX");
}

#[test]
fn jump_to_latest_is_a_floating_control_and_preserves_drafts() {
    for count in [30, 500] {
        let mut s = Screen::new(840., 600.);
        assert!(s.jump_button().is_none());
        let room = &mut s.app.rooms[0];
        let sample = room.messages[0].clone();
        room.messages = (0..count)
            .map(|i| Message {
                id: format!("$row{i}"),
                body: format!("Реплика {i}").into(),
                ..sample.clone()
            })
            .collect();
        room.draft = "Черновик".into();
        s.settle();
        assert!(s.jump_button().is_none());
        s.frame(vec![
            Event::PointerMoved(pos2(635., 280.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 286.),
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..30 {
            s.frame(vec![]);
        }
        let button = s.jump_button().unwrap();
        assert!(
            button.right() < s.bounds.right() - 16. && button.bottom() < s.find("Черновик").top()
        );
        s.click(button.center(), PointerButton::Primary);
        for _ in 0..30 {
            s.frame(vec![]);
        }
        assert!(s.jump_button().is_none(), "{count}");
        assert!(
            s.bounds
                .contains_rect(s.find(&format!("Реплика {}", count - 1)))
        );
        assert_eq!(s.app.rooms[0].draft, "Черновик");
    }
}
#[test]
fn jump_from_history_returns_to_the_live_tail() {
    let mut s = Screen::new(900., 620.);
    let r = &mut s.app.rooms[0];
    r.draft = "черновик".into();
    r.archive = Some(Default::default());
    s.settle();
    let button = s.jump_button().unwrap();
    s.click(button.center(), PointerButton::Primary);
    assert!(s.app.rooms[0].archive.is_none());
    assert!(s.jump_button().is_none());
    assert_eq!(s.app.rooms[0].draft, "черновик");
}

#[test]
fn jump_badge_counts_live_incoming_messages_only() {
    let mut s = Screen::new(840., 600.);
    let room = &mut s.app.rooms[0];
    let id = room.id.clone().unwrap();
    let sample = room.messages[0].clone();
    let incoming = |event: &str| Message {
        id: event.into(),
        body: "Новое сообщение".into(),
        ..sample.clone()
    };
    room.muted = true;
    room.messages = (0..35).map(|i| incoming(&format!("$row{i}"))).collect();
    s.settle();
    let wheel = |delta| {
        vec![
            Event::PointerMoved(pos2(635., 280.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., delta),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    s.frame(wheel(380.));
    for _ in 0..30 {
        s.frame(vec![]);
    }
    let plain = s.jump_button().unwrap();
    s.app.apply(Update::Text(id.clone(), incoming("$new")));
    s.app.apply(Update::Text(id.clone(), incoming("$new")));
    s.app.apply(Update::Text(
        id.clone(),
        Message {
            sender: s.app.me.clone(),
            ..incoming("$self")
        },
    ));
    s.app.apply(Update::Flags(id.clone(), true, 0));
    s.app.apply(Update::Reaction(
        id.clone(),
        "$react".into(),
        "$new".into(),
        "👍".into(),
        sample.sender.clone(),
    ));
    s.app.apply(Update::Text(id.clone(), incoming("$second")));
    s.settle();
    let button = s.jump_button().unwrap();
    assert!(button.contains(s.find("2").center()));
    assert_eq!(plain.bottom(), button.bottom());
    assert_eq!(s.app.rooms[0].unread, 0);
    s.app.apply(Update::Removed(id.clone(), "$new".into()));
    s.settle();
    assert!(button.contains(s.find("1").center()));
    s.frame(wheel(-2500.));
    for _ in 0..60 {
        s.frame(vec![]);
    }
    assert!(s.jump_button().is_none());
    s.frame(wheel(380.));
    s.settle();
    assert_eq!(s.jump_button(), Some(plain));
}

#[test]
fn jump_badge_in_archive_waits_for_decryption_and_resets_on_click() {
    let mut s = Screen::new(900., 620.);
    let room = &mut s.app.rooms[0];
    let id = room.id.clone().unwrap();
    let sample = room.messages[0].clone();
    let event = |name: &str| {
        Update::Text(
            id.clone(),
            Message {
                id: name.into(),
                ..sample.clone()
            },
        )
    };
    s.app.apply(Update::Undecrypted(id.clone(), "$old".into()));
    s.app.apply(Update::History(
        id.clone(),
        Page::Recent,
        None,
        vec![event("$archive")],
    ));
    s.settle();
    let plain = s.jump_button().unwrap();
    s.app.apply(Update::Resolved(
        id.clone(),
        "$old".into(),
        Some(Box::new(event("$old"))),
    ));
    s.app.apply(Update::Undecrypted(id.clone(), "$new".into()));
    s.settle();
    assert_eq!(s.jump_button(), Some(plain));
    s.app.apply(Update::Resolved(
        id.clone(),
        "$new".into(),
        Some(Box::new(event("$new"))),
    ));
    s.settle();
    assert!(s.jump_button().unwrap().contains(s.find("1").center()));
    for i in 1..=99 {
        s.app.apply(event(&format!("$live{i}")));
    }
    s.settle();
    let badge = s.find("99+");
    assert!(s.jump_button().unwrap().contains_rect(badge));
    s.click(badge.center(), PointerButton::Primary);
    s.settle();
    assert!(s.app.rooms[0].archive.is_none());
    assert!(s.jump_button().is_none());
    assert!(s.app.rooms[0].jump_unread.messages.is_empty());
}

fn mention_screen() -> Screen {
    let mut s = Screen::new(1000., 700.);
    let room = &mut s.app.rooms[0];
    room.direct = false;
    s.app.me = "@myself:example.org".into();
    for (id, name) in [
        ("@ivan:example.org", "Харитонов Иван"),
        ("@ilya:example.org", "Харитонов Илья"),
        ("@myself:example.org", "Харитонов Я"),
        ("@left:example.org", "Харитонов Бывший"),
    ] {
        let mut member = avatars::Member::new(Some(name), None);
        member.joined = !id.starts_with("@left");
        room.members.insert(id.into(), member);
    }
    s.settle();
    s.left("Сообщение");
    s
}
fn mention_key(key: egui::Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}
#[test]
fn mention_keyboard_search_enter_and_send() {
    let mut s = mention_screen();
    s.frame(vec![Event::Text("Привет 👋 @харит".into())]);
    s.settle();
    assert!(s.find("Харитонов Иван").top() < s.find("Харитонов Илья").top());
    s.find("@ilya:example.org");
    assert!(
        !s.text
            .iter()
            .any(|(t, _)| t == "@left:example.org" || t == "@myself:example.org")
    );
    s.frame(vec![mention_key(egui::Key::ArrowDown)]);
    s.frame(vec![mention_key(egui::Key::Enter)]);
    s.settle();
    assert_eq!(s.app.rooms[0].draft, "Привет 👋 @Харитонов Илья ");
    assert_eq!(s.app.rooms[0].messages.len(), 3);
    let mut release = mention_key(egui::Key::Enter);
    if let Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    s.frame(vec![release, Event::Text("**готово**".into())]);
    s.frame(vec![mention_key(egui::Key::Enter)]);
    s.settle();
    let msg = s.app.rooms[0].messages.last().unwrap();
    assert_eq!(&*msg.body, "Привет 👋 @Харитонов Илья готово");
    assert_eq!(msg.mentions, ["@ilya:example.org"]);
    let json = matrix_sdk::ruma::exports::serde_json::to_value(msg.body.content()).unwrap();
    let html = json["formatted_body"].as_str().unwrap();
    assert!(
        html.contains("https://matrix.to/#/@ilya:example.org"),
        "{html}"
    );
    assert!(html.contains("<strong>готово</strong>"));
}
#[test]
fn mention_mouse_multiple_and_escape() {
    let mut s = mention_screen();
    s.frame(vec![Event::Text("mail@ivan".into())]);
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t == "@ivan:example.org"));
    s.frame(vec![Event::Text(" @ИВА".into())]);
    s.settle();
    s.left("Харитонов Иван");
    assert_eq!(s.app.rooms[0].draft, "mail@ivan @Харитонов Иван ");
    s.frame(vec![Event::Text("@ily".into())]);
    s.settle();
    s.left("@ilya:example.org");
    s.frame(vec![Event::Text("@хар".into())]);
    s.settle();
    s.frame(vec![mention_key(egui::Key::Escape)]);
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t == "@ivan:example.org"));
    s.frame(vec![mention_key(egui::Key::Enter)]);
    s.settle();
    let msg = s.app.rooms[0].messages.last().unwrap();
    assert_eq!(msg.mentions, ["@ilya:example.org", "@ivan:example.org"]);
    assert_eq!(&*msg.body, "mail@ivan @Харитонов Иван @Харитонов Илья @хар");
}

#[test]
fn resumed_backup_fetches_only_missing_keys_and_still_indexes() {
    let (session, mut rx) = Session::fixture();
    let mut p = Preview {
        session: Some(session),
        online: true,
        ..Default::default()
    };
    p.apply(Update::BackupResumed);
    for n in 0..38 {
        let id = Id::try_from(format!("!r{n}:example.org")).unwrap();
        p.apply(Update::Room(id, format!("room {n}")));
    }
    p.request_visible_history();
    assert!(matches!(rx.try_recv(), Ok(Command::RefreshIndex)));
    assert!(rx.try_recv().is_err());
    let quiet = p.rooms[4].id.clone().unwrap();
    p.apply(Update::Quiet(quiet.clone()));
    p.request_visible_history();
    assert!(matches!(rx.try_recv(),Ok(Command::History(id,Page::Resume)) if id==quiet));
    let missing = p.rooms[7].id.clone().unwrap();
    p.apply(Update::Undecrypted(missing.clone(), "$missing".into()));
    p.request_visible_history();
    assert!(matches!(rx.try_recv(),Ok(Command::RoomKeys(id,_,_,true)) if id==missing));
    assert!(rx.try_recv().is_err());
    p.apply(Update::Recovered(Ok(true)));
    assert!(p.rooms.iter().all(|r| r.sweep));
}

#[test]
fn updater_shows_download_progress_and_offers_restart_even_outside_settings() {
    let mut s = Screen::new(900., 620.);
    let (update, finish) = updater::Updater::fixture();
    s.app.updater = update;
    s.app.preferences_page = settings::Page::Updates;
    s.app.settings = true;
    s.settle();
    s.find("62%");
    s.find("5.0 из 8.0 МБ");
    s.left("Готово");
    assert!(!s.app.settings);
    s.app.rooms[0].draft = "черновик".into();
    finish();
    s.settle();
    s.find("Обновление установлено");
    s.find("Несохранённые черновики будут потеряны.");
    assert!(!s.app.updater.restart_requested());
    s.left("Позже");
    assert!(!s.app.updater.restart_requested());
    assert_eq!(s.app.rooms[0].draft, "черновик");
    assert!(!s.text.iter().any(|(t, _)| t == "Обновление установлено"));
    s.app.settings = true;
    s.settle();
    s.left("Перезапустить TMTX");
    s.left("Перезапустить");
    assert!(s.app.updater.restart_requested());
}

#[test]
fn login_cancel_preserves_retry_without_password_or_logout() {
    for resume in [false, true] {
        let mut s = Screen::new(720., 480.);
        let (mut session, mut commands) = Session::fixture();
        session.started -= std::time::Duration::from_secs(150);
        s.app = Preview {
            session: Some(session),
            resume_pending: resume,
            user: "tester".into(),
            server: "https://example.org".into(),
            ..Default::default()
        };
        s.settle();
        assert!(s.bounds.contains_rect(s.find("Время ожидания · 2:30")));
        assert!(s.bounds.contains_rect(s.find("Отмена")));
        if resume {
            s.frame(vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            s.settle();
        } else {
            s.left("Отмена");
        }
        s.find("Отменяем вход…");
        assert!(s.app.session.as_ref().unwrap().stopping());
        assert!(matches!(
            commands.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ));
        s.app.apply(Update::End(""));
        s.settle();
        s.find("Войти");
        assert!(s.app.password.is_empty());
        assert_eq!(s.app.user, "tester");
        assert_eq!(s.app.server, "https://example.org");
        assert_eq!(s.app.resume_pending, resume);
    }
}

#[test]
fn successful_login_racing_cancel_keeps_resume_available() {
    let mut s = Screen::new(720., 480.);
    let (session, _commands) = Session::fixture();
    s.app = Preview {
        session: Some(session),
        ..Default::default()
    };
    s.settle();
    s.left("Отмена");
    s.app.apply(Update::Identity(
        "@tester:example.org".into(),
        "DEVICE".into(),
    ));
    s.app.apply(Update::Online(true));
    s.settle();
    s.find("Отменяем вход…");
    s.app.apply(Update::End("Сеанс сохранён."));
    s.settle();
    s.find("Продолжить сохранённый сеанс");
}

#[test]
fn room_names_in_details_and_chat_survive_partial_sync() {
    let mut s = Screen::new(1080., 720.);
    let (session, mut rx) = Session::fixture();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    let r = &mut s.app.rooms[0];
    let id = r.id.clone().unwrap();
    let user = "@ivan:example.org";
    let other = "@ira:example.org";
    r.direct = false;
    r.messages[0].sender = user.into();
    r.record_read(user.into(), "$demo1".into());
    r.reactions.insert(
        "$react".into(),
        ("$demo1".into(), "👍".into(), other.into()),
    );
    s.settle();
    assert!(matches!(rx.try_recv(), Ok(Command::MentionMembers(room)) if room == id));
    s.app.apply(Update::MentionMembers(
        id,
        Some(
            [
                (user.into(), avatars::Member::new(Some("Иван Петров"), None)),
                (other.into(), avatars::Member::new(Some("Ирина"), None)),
            ]
            .into(),
        ),
    ));
    s.settle();
    s.find("Иван Петров");
    s.right("Мне нравится бирюзовый. А тебе?");
    s.left("Прочтения и реакции");
    s.find("Ирина");
    assert!(s.text.iter().filter(|(t, _)| t == "Иван Петров").count() >= 2);
    assert!(!s.text.iter().any(|(t, _)| t == user || t == other));
    let r = &mut s.app.rooms[0];
    r.peer = Some(user.into());
    r.title = user.into();
    assert_eq!(r.chat_title(), "Иван Петров");
    r.title = "Работа".into();
    assert_eq!(r.chat_title(), "Работа");
    assert_eq!(r.display("@unknown:example.org"), "@unknown:example.org");
}

#[test]
fn reaction_details_align_modified_emoji_with_read_receipts() {
    let mut s = Screen::new(1080., 720.);
    let r = &mut s.app.rooms[0];
    r.record_read("@reader:example.org".into(), "$demo1".into());
    let keys = ["👍🏻", "👍🏽", "❤️", "👩‍💻", "OK"];
    for (i, key) in keys.iter().enumerate() {
        r.reactions.insert(
            format!("$react{i}"),
            (
                "$demo1".into(),
                (*key).into(),
                format!("@user{i}:example.org"),
            ),
        );
    }
    s.settle();
    s.right("Мне нравится бирюзовый. А тебе?");
    s.left("Прочтения и реакции");
    let x = s.find("@reader:example.org").left();
    for i in 0..keys.len() {
        let name = s.find(&format!("@user{i}:example.org"));
        assert!((name.left() - x).abs() < 2.);
    }
}

#[test]
fn reaction_follows_last_row_only_at_bottom() {
    for count in [35, 500] {
        let mut s = Screen::new(840., 600.);
        let r = &mut s.app.rooms[0];
        let id = r.id.clone().unwrap();
        let sample = r.messages[0].clone();
        r.messages = (0..count)
            .map(|i| Message {
                id: format!("$row{i}"),
                body: format!("Текст {i}").into(),
                ..sample.clone()
            })
            .collect();
        let last = r.messages.last().unwrap().id.clone();
        let react = |key: &str| {
            Update::Reaction(
                id.clone(),
                format!("$react{key}"),
                last.clone(),
                key.into(),
                "Вы".into(),
            )
        };
        s.settle();
        let old = s.app.rooms[0].previous_offset;
        s.app.apply(react("👍"));
        s.settle();
        assert!(s.app.rooms[0].previous_offset > old);
        assert!(s.jump_button().is_none());
        assert!(s.find("1").bottom() < s.find("Сообщение").top());
        s.frame(vec![
            Event::PointerMoved(pos2(635., 280.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 320.),
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..45 {
            s.frame(vec![]);
        }
        let offset = s.app.rooms[0].previous_offset;
        assert!(s.jump_button().is_some());
        s.app.apply(react("🔥"));
        s.settle();
        assert!((s.app.rooms[0].previous_offset - offset).abs() < 1.);
        assert!(s.jump_button().is_some());
    }
}

#[test]
fn loading_and_evicting_images_preserves_the_visible_message() {
    for (count, dimensions) in [
        (35, None),
        (500, Some((1600, 900))),
        (500, Some((600, 1200))),
    ] {
        let mut s = Screen::new(1080., 800.);
        let room = &mut s.app.rooms[0];
        let id = room.id.clone().unwrap();
        let sample = room.messages[0].clone();
        let middle = count / 2;
        room.messages = (0..count)
            .map(|i| Message {
                id: format!("$row{i}"),
                body: format!("Реплика {i}").into(),
                ..sample.clone()
            })
            .collect();
        let photo = &mut room.messages[middle - 1];
        photo.media = Some(Box::new(network::Media {
            dimensions,
            waveform: vec![],
            poster: None,
            name: "photo.png".into(),
            kind: network::MediaKind::Image,
            duration: None,
            size: Some(400_000),
            source: matrix_sdk::ruma::events::room::MediaSource::Plain(
                "mxc://example.org/photo".into(),
            ),
        }));
        photo.body = "Изображение · photo.png".into();
        let event = photo.id.clone();
        let anchor = format!("Реплика {middle}");
        s.settle();
        s.ctx
            .memory_mut(|m| m.data.insert_temp("jump".into(), middle));
        s.settle();
        let before = s.find(&anchor).min.y;
        assert!(s.jump_button().is_some());
        // Deliberately use a portrait texture even when the sender claimed landscape.
        s.app.media.test_thumbnail(&s.ctx, id.clone(), event);
        for _ in 0..3 {
            s.frame(vec![]);
            assert!((before - s.find(&anchor).min.y).abs() < 1.);
        }
        s.app.media.release_graphics();
        s.settle();
        assert!((before - s.find(&anchor).min.y).abs() < 1.);
    }
}

#[test]
fn public_directory_filters_pages_and_requires_explicit_join() {
    use matrix_sdk::ruma::{directory::PublicRoomsChunkInit, room_id};
    use network::create::{Listing, Opened, Start};
    let book = room_id!("!book:example.org").to_owned();
    let item = |name: &str| {
        let mut room = matrix_sdk::ruma::directory::PublicRoomsChunk::from(PublicRoomsChunkInit {
            room_id: book.clone(),
            num_joined_members: 5u32.into(),
            world_readable: false,
            guest_can_join: false,
        });
        room.name = Some(name.into());
        room.topic = Some("Обсуждаем книги".into());
        Listing {
            room,
            joined: false,
            unencrypted: false,
        }
    };
    let mut s = Screen::new(1000., 700.);
    let (session, mut rx) = Session::fixture();
    s.app.me = "@alex:example.org".into();
    s.app.session = Some(session);
    s.app.online = true;
    s.app.backup_ready = true;
    s.app.create.open();
    s.settle();
    s.left("Публичные комнаты");
    s.find("example.org");
    let Command::PublicRooms(first, q, None) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert!(q.is_empty());
    s.app.apply(Update::PublicRooms(
        first,
        Ok((vec![item("Книжный клуб")], Some("page".into()))),
    ));
    s.settle();
    s.left("Показать ещё");
    let Command::PublicRooms(page, _, Some(token)) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(token, "page");
    s.left("Название, адрес или описание");
    s.frame(vec![Event::Text("книж".into())]);
    for _ in 0..28 {
        s.frame(vec![]);
    }
    let Command::PublicRooms(search, q, None) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(q, "книж");
    s.app.apply(Update::PublicRooms(
        page,
        Ok((vec![item("Устарело")], None)),
    ));
    s.app.apply(Update::PublicRooms(search, Ok((vec![], None))));
    s.settle();
    s.left("Книжный клуб");
    s.find("Обсуждаем книги");
    assert!(rx.try_recv().is_err());
    s.left("Назад");
    s.find("книж");
    s.left("Книжный клуб");
    s.left("Вступить");
    assert!(
        matches!(rx.try_recv(), Ok(Command::Start(Start::Public {id,join:true,..})) if id==book)
    );
    s.app
        .apply(Update::Started(Ok(Opened::Unencrypted(book.clone()))));
    s.settle();
    assert!(s.app.by_id(&book).is_none());
    assert!(
        !s.text
            .iter()
            .any(|(t, _)| t == "Вступить" || t == "Открыть")
    );
    s.left("Назад");
    s.find("Вы в комнате");
}
