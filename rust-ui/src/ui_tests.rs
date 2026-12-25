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

#[test]
fn older_pages_preserve_live_events_and_draft() {
    let id = Id::try_from("!r:example.org").unwrap();
    let mut p = Preview::default();
    p.apply(Update::Room(id.clone(), "test".into()));
    let text = |n: usize| {
        Update::Text(
            id.clone(),
            Message {
                media: None,
                time: "12:00".into(),
                id: format!("$e{n}"),
                sender: "@a:example.org".into(),
                reply: None,
                body: format!("текст {n}"),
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
    let phrase = "  Фраза  с пробелами  ";
    s.left("Восстановить");
    s.app.recovery = Zeroizing::new(phrase.into());
    s.settle();
    assert!(!s.text.iter().any(|(t, _)| t.contains(phrase)));
    s.left("Показать");
    assert!(s.app.reveal);
    s.left("Отмена");
    assert!(!s.app.reveal && s.app.recovery.is_empty());
    s.left("Восстановить");
    s.app.recovery = Zeroizing::new(phrase.into());
    s.settle();
    s.left("Восстановить ключи");
    assert!(
        matches!(rx.try_recv(),Ok(Command::Recover(room,key)) if room==id && key.as_str()==phrase)
    );
    assert!(s.app.recovery.is_empty() && s.app.rooms[0].loading);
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
fn missing_banner_disappears_when_live_text_arrives() {
    for width in [720., 1200.] {
        let mut s = Screen::new(width, 700.);
        let id = Id::try_from("!r:example.org").unwrap();
        let (session, _rx) = Session::fixture();
        s.app.rooms[0].id = Some(id.clone());
        s.app.session = Some(session);
        s.app.online = true;
        s.app.apply(Update::Undecrypted(id.clone(), "$m".into()));
        s.settle();
        assert!(
            s.text
                .iter()
                .any(|(t, _)| t.starts_with("Не удалось расшифровать"))
        );
        s.app.apply(Update::Resolved(
            id.clone(),
            "$m".into(),
            Some(Box::new(Update::Text(
                id,
                Message {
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
        assert!(
            !s.text
                .iter()
                .any(|(t, _)| t.starts_with("Не удалось расшифровать"))
        );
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
        s.left("Закрыть");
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
    assert_eq!(s.app.current, 1);
    assert!(!s.text.iter().any(|(t, _)| t == "Анна"));
    s.left("Личные");
    assert_eq!(s.app.current, 2);
    s.left("Комнаты");
    assert_eq!(s.app.current, 1);
    s.left("Новые");
    assert_eq!(s.app.current, 1);
    s.left("Все");
    s.left("Пространства");
    s.left("Друзья");
    assert_eq!(s.app.current, 0);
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
    for palette in 0..3 {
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
    assert!(s.text.iter().any(|(t, _)| t == "Выйти"));
    assert!(!s.text.iter().any(|(t, _)| t == "Проверить устройство"));
    s.app
        .apply(Update::Identity("@test:example.org".into(), "TEST".into()));
    s.settle();
    assert!(s.text.iter().any(|(t, _)| t == "Проверить устройство"));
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
    for confirm in [false, true] {
        s.app
            .paste
            .start(&s.ctx, id.clone(), Some(vec![path.clone()]), None);
        for _ in 0..50 {
            s.settle();
            if s.text.iter().any(|(t, _)| t == "Отправить вложения") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(commands.try_recv().is_err());
        if confirm {
            s.left("Отправить вложения");
            assert!(
                matches!(commands.try_recv(),Ok(Command::Upload(r,files)) if r==id && files[0].name=="file.txt")
            );
            s.app.apply(Update::Uploaded(id.clone(), 1));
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
    screen.find("тест истории");
    screen.app.apply(Update::Removed(room, "$old".into()));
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
