// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::ruma::exports::serde_json::{Value, json};

fn content(text: &str) -> Value {
    json!(Body::draft(text).content())
}

#[test]
fn telegram_to_matrix_and_back() {
    let source = "**Привет __Мир__** 👋\n~~старое~~ ++важное++ `x < y && y > 1`\n[Документы](https://example.org/a_(b)?x=1&z=2)\n> Ответ\n||развязка||";
    let json = content(source);
    assert_eq!(json["msgtype"], "m.text");
    assert_eq!(json["format"], "org.matrix.custom.html");
    assert_eq!(
        json["body"],
        "Привет Мир 👋\nстарое важное x < y && y > 1\nДокументы (https://example.org/a_(b)?x=1&z=2)\n> Ответ\n[Спойлер]"
    );
    let html = json["formatted_body"].as_str().unwrap();
    assert!(html.contains("<strong>Привет <em>Мир</em></strong>"));
    assert!(html.contains("<del>старое</del> <u>важное</u>"));
    assert!(html.contains("<code>x &lt; y &amp;&amp; y &gt; 1</code>"));
    assert!(html.contains("?x=1&amp;z=2"));
    assert!(html.contains("<span data-mx-spoiler>развязка</span>"));
    let sync = Body::incoming("fallback".into(), Some(FormattedBody::html(html)));
    assert_eq!(&*sync, json["body"].as_str().unwrap());
    assert_eq!(content(&sync.editable()), json);
    let forwarded = sync.forwarded("@a:example.org", true);
    let synced = Body::incoming(
        String::new(),
        Some(FormattedBody::html(
            json!(forwarded.content())["formatted_body"]
                .as_str()
                .unwrap(),
        )),
    );
    assert_eq!(
        json!(synced.forwarded("@b:example.org", false).content()),
        json
    );
}

#[test]
fn literal_text_and_fences() {
    for s in [
        "один\n\n  два\n",
        "2 * 3 * 4",
        "a_b_c",
        "**не закрыто",
        "https://example.org/a__b__c",
        "<b>буквально</b>",
    ] {
        assert_eq!(content(s), json!({"msgtype":"m.text","body":s}));
    }
    assert_eq!(content(r"\**текст\**")["body"], "**текст**");
    let plain = Body::incoming("**обычный текст**".into(), None);
    assert_eq!(json!(plain.content()), content(&plain.editable()));
    let code = content("```rust\nif a < b {\n    **literal**\n}\n```");
    assert_eq!(
        code["formatted_body"],
        "<pre><code>if a &lt; b {\n    **literal**\n}</code></pre>"
    );
    assert_eq!(code["body"], "if a < b {\n    **literal**\n}");
    let long = "[".repeat(60000);
    assert_eq!(&*Body::draft(&long), long);
}

#[test]
fn element_html_strips_reply_and_disallows_active_content() {
    let html = r#"<mx-reply><blockquote>старое</blockquote></mx-reply><strong onclick="x">ответ</strong><br><span data-mx-spoiler="сюжет">секрет</span><a href="javascript:x">текст</a><img src="https://example.org/icon">"#;
    let body = Body::incoming("запасной текст".into(), Some(FormattedBody::html(html)));
    assert_eq!(&*body, "ответ\n[Спойлер]текст");
    let data = json!(body.content());
    let serialized = data["formatted_body"].as_str().unwrap();
    for forbidden in ["onclick", "javascript", "<img", "старое"] {
        assert!(!serialized.contains(forbidden));
    }
    for bad in [
        "javascript:x",
        "file:///tmp/x",
        "https://user@example.org",
        "data:text/html,test",
    ] {
        let s = format!("[текст]({bad})");
        assert_eq!(content(&s)["body"], s);
    }
    assert_eq!(
        content("**<b> & x**")["formatted_body"],
        "<strong>&lt;b&gt; &amp; x</strong>"
    );
}

#[test]
fn safe_automatic_links() {
    assert_eq!(
        bare_url("https://example.org/a_(b)). хвост"),
        Some("https://example.org/a_(b)")
    );
    assert!(bare_url("https://name:pw@example.org").is_none());
    assert!(bare_url("file:///tmp/no").is_none());
}

#[test]
fn inner_punctuation_does_not_unhide_spoilers() {
    assert_eq!(content("||текст с **ошибкой||")["body"], "[Спойлер]");
    assert_eq!(
        content("**https://example.org/a_b**")["body"],
        "https://example.org/a_b"
    );
}
