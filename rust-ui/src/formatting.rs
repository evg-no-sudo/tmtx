// SPDX-License-Identifier: GPL-3.0-or-later
//! Only drafts are Markdown. Sync, history and forwards use explicit Matrix formatting.
mod composer;
mod markdown;
#[cfg(test)]
mod tests;
mod view;

pub use composer::{menu, shortcuts};
use matrix_sdk::ruma::events::room::message::{
    FormattedBody, MessageFormat, RoomMessageEventContent,
};
use std::sync::Arc;
pub use view::Display;

#[derive(Clone, Debug, Hash)]
pub struct Body {
    plain: String,
    rich: Option<Arc<[Node]>>,
}

#[derive(Clone, Debug, Hash)]
enum Node {
    Text(String),
    Mark(Mark, Vec<Node>),
}

#[derive(Clone, Debug, PartialEq, Hash)]
enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Pre,
    Quote,
    Spoiler,
    Link(String),
}

impl From<String> for Body {
    fn from(plain: String) -> Self {
        Self { plain, rich: None }
    }
}
impl From<&str> for Body {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
impl std::ops::Deref for Body {
    type Target = str;
    fn deref(&self) -> &str {
        &self.plain
    }
}

impl Body {
    fn from_nodes(nodes: Vec<Node>) -> Self {
        let mut plain = String::new();
        render(&nodes, Output::Plain, &mut plain);
        let rich = nodes
            .iter()
            .any(|n| matches!(n, Node::Mark(..)))
            .then(|| nodes.into());
        Self { plain, rich }
    }

    pub fn draft(text: &str) -> Self {
        Self::with_mentions(text, &[]).0
    }

    pub fn with_mentions(text: &str, tags: &[crate::mentions::Tag]) -> (Self, Vec<String>) {
        let mut users = Vec::new();
        let Some(nodes) = markdown::parse(text, tags, &mut users) else {
            return (text.into(), vec![]);
        };
        users.sort_unstable();
        users.dedup();
        (Self::from_nodes(nodes), users)
    }

    pub fn incoming(plain: String, formatted: Option<FormattedBody>) -> Self {
        if let Some(f) = formatted
            && f.format == MessageFormat::Html
            && f.body.len() <= 65536
        {
            let doc = ruma_html::Html::parse(&f.body);
            doc.sanitize();
            let nodes = read_html(doc.children(), false);
            let body = Self::from_nodes(nodes);
            if body.rich.is_some() && !body.trim().is_empty() {
                return body;
            }
        }
        plain.into()
    }

    pub fn content(&self) -> RoomMessageEventContent {
        if let Some(nodes) = &self.rich {
            let mut html = String::new();
            render(nodes, Output::Html, &mut html);
            RoomMessageEventContent::text_html(&self.plain, html)
        } else {
            RoomMessageEventContent::text_plain(&self.plain)
        }
    }

    pub fn editable(&self) -> String {
        let mut text = String::new();
        if let Some(nodes) = &self.rich {
            render(nodes, Output::Markdown, &mut text);
        } else {
            if Self::draft(self).rich.is_none() && !self.contains('\\') {
                return self.to_string();
            }
            markdown::literal(self, &mut text);
        }
        text
    }

    pub fn forwarded(&self, sender: &str, credit: bool) -> Self {
        let (author, rest) = crate::network::forwarded(self);
        let mut nodes = Vec::new();
        if credit {
            nodes.push(Node::Text(format!(
                "Переслано от {}\n",
                author.unwrap_or(sender)
            )));
        }
        if let Some(original) = &self.rich {
            let mut original = original.to_vec();
            if author.is_some()
                && let Some(Node::Text(text)) = original.first_mut()
                && text.starts_with(&self[..self.len() - rest.len()])
            {
                text.drain(..self.len() - rest.len());
            }
            nodes.extend(original);
        } else {
            nodes.push(Node::Text(rest.to_owned()));
        }
        Self::from_nodes(nodes)
    }
}

// Keep punctuation outside a URL and leave paired parentheses in paths intact.
fn bare_url(text: &str) -> Option<&str> {
    if !text.starts_with("https://") && !text.starts_with("http://") {
        return None;
    }
    let end = text
        .get(..text.floor_char_boundary(4097))
        .unwrap_or(text)
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '«' | '»' | '|' | '`'))
        .unwrap_or(text.len().min(4097));
    if end > 4096 {
        return None;
    }
    let mut url = text[..end].trim_end_matches(['.', ',', '!', '?', ':', ';']);
    if url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
        url = &url[..url.len() - 1];
    }
    link(url).map(|_| url)
}

fn link(s: &str) -> Option<String> {
    if s.contains(|c: char| {
        c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\\')
    }) {
        return None;
    }
    let url = url::Url::parse(s).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

#[derive(Clone, Copy, PartialEq)]
enum Output {
    Plain,
    Html,
    Markdown,
}

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

fn render(nodes: &[Node], mode: Output, out: &mut String) {
    use Mark::*;
    for (i, node) in nodes.iter().enumerate() {
        match node {
            Node::Text(s) => match mode {
                Output::Html => {
                    // A block already creates its own line break in Matrix clients.
                    let s = if i > 0 && matches!(nodes[i - 1], Node::Mark(Quote | Pre, _)) {
                        s.strip_prefix('\n').unwrap_or(s)
                    } else {
                        s
                    };
                    for (i, line) in s.split('\n').enumerate() {
                        if i > 0 {
                            out.push_str("<br>");
                        }
                        escape(line, out);
                    }
                }
                Output::Plain => out.push_str(s),
                Output::Markdown => markdown::literal(s, out),
            },
            Node::Mark(mark, children) => {
                if mode == Output::Plain && *mark == Spoiler {
                    out.push_str(gettext!("[Спойлер]"));
                    continue;
                }
                let (tag, marker) = match mark {
                    Bold => ("strong", "**"),
                    Italic => ("em", "__"),
                    Strike => ("del", "~~"),
                    Underline => ("u", "++"),
                    Code => ("code", "`"),
                    Pre => ("pre", "```\n"),
                    Quote => ("blockquote", "> "),
                    Spoiler => ("span", "||"),
                    Link(_) => ("a", "["),
                };
                match mode {
                    Output::Html => {
                        out.push('<');
                        out.push_str(tag);
                        match mark {
                            Spoiler => out.push_str(" data-mx-spoiler"),
                            Link(url) => {
                                out.push_str(" href=\"");
                                escape(url, out);
                                out.push('"');
                            }
                            _ => (),
                        }
                        out.push('>');
                        if *mark == Pre {
                            out.push_str("<code>");
                        }
                    }
                    Output::Markdown => out.push_str(marker),
                    Output::Plain if *mark == Quote => out.push_str("> "),
                    _ => (),
                }
                let start = out.len();
                if matches!(mark, Code | Pre) {
                    for child in children {
                        if let Node::Text(s) = child {
                            if mode == Output::Html {
                                escape(s, out);
                            } else {
                                out.push_str(s);
                            }
                        }
                    }
                } else {
                    render(children, mode, out);
                }
                match mode {
                    Output::Html => {
                        if *mark == Pre {
                            out.push_str("</code>");
                        }
                        out.push_str("</");
                        out.push_str(tag);
                        out.push('>');
                    }
                    Output::Markdown => match mark {
                        Link(url) => {
                            out.push_str("](");
                            out.push_str(url);
                            out.push(')');
                        }
                        Quote => (),
                        Pre => out.push_str("\n```"),
                        _ => out.push_str(marker),
                    },
                    Output::Plain => {
                        if let Link(url) = mark
                            && &out[start..] != url
                            && !(out[start..].starts_with('@')
                                && url
                                    .strip_prefix("https://matrix.to/#/")
                                    .is_some_and(|id| matrix_sdk::ruma::UserId::parse(id).is_ok()))
                        {
                            out.push_str(" (");
                            out.push_str(url);
                            out.push(')');
                        }
                    }
                }
            }
        }
    }
}

// Convert the sanitized fragment to a small, inert set of styles. Never load images or CSS.
fn read_html(children: ruma_html::Children, literal: bool) -> Vec<Node> {
    use Mark::*;
    let mut nodes = Vec::new();
    let mut after_block = false;
    for child in children {
        let Some(el) = child.as_element() else {
            if let Some(text) = child.as_text() {
                let s = text.borrow().to_string();
                if after_block && !s.starts_with('\n') {
                    nodes.push(Node::Text("\n".into()));
                }
                nodes.push(Node::Text(s));
                after_block = false;
            }
            continue;
        };
        let name = el.name.local.as_ref();
        if name == "br" {
            nodes.push(Node::Text("\n".into()));
            after_block = false;
            continue;
        }
        let block = matches!(name, "p" | "div" | "li" | "pre" | "blockquote");
        if !literal
            && (after_block || block)
            && !nodes.is_empty()
            && !matches!(nodes.last(),Some(Node::Text(s)) if s.ends_with('\n'))
        {
            nodes.push(Node::Text("\n".into()));
        }
        after_block = block;
        let attr = |key: &str| {
            el.attrs
                .borrow()
                .iter()
                .find(|a| a.name.local.as_ref() == key)
                .map(|a| a.value.to_string())
        };
        let mark = match name {
            "strong" | "b" => Some(Bold),
            "em" | "i" => Some(Italic),
            "u" => Some(Underline),
            "del" | "s" | "strike" => Some(Strike),
            "code" => Some(Code),
            "pre" => Some(Pre),
            "blockquote" => Some(Quote),
            "span" if attr("data-mx-spoiler").is_some() => Some(Spoiler),
            "a" => attr("href").and_then(|s| link(&s)).map(Link),
            _ => None,
        };
        let inner = read_html(
            child.children(),
            literal || matches!(mark, Some(Code | Pre)),
        );
        if !literal
            && let Some(mark) = mark
            && !inner.is_empty()
        {
            nodes.push(Node::Mark(mark, inner));
        } else {
            nodes.extend(inner);
        }
    }
    // A forward caption and its terminating <br> must stay together when the
    // user forwards the message again without attribution.
    let mut merged = Vec::new();
    for node in nodes {
        match (merged.last_mut(), node) {
            (Some(Node::Text(old)), Node::Text(s)) => old.push_str(&s),
            (_, n) => merged.push(n),
        }
    }
    merged
}
