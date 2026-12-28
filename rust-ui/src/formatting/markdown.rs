// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Mark, Node, link};

const MARKERS: &[(&str, Mark)] = &[
    ("**", Mark::Bold),
    ("__", Mark::Italic),
    ("~~", Mark::Strike),
    ("++", Mark::Underline),
    ("||", Mark::Spoiler),
    ("*", Mark::Italic),
    ("_", Mark::Italic),
];

fn special(c: char) -> bool {
    matches!(
        c,
        '\\' | '*' | '_' | '~' | '+' | '|' | '`' | '[' | ']' | '>'
    )
}

pub(super) fn literal(s: &str, out: &mut String) {
    for c in s.chars() {
        if special(c) {
            out.push('\\');
        }
        out.push(c);
    }
}

pub(super) fn parse(
    text: &str,
    tags: &[crate::mentions::Tag],
    users: &mut Vec<String>,
) -> Option<Vec<Node>> {
    if text.len() > 65536 || (tags.is_empty() && !text.contains(special)) {
        return None;
    }
    // Bound lookahead even for a long series of unmatched brackets or fences.
    let mut budget = 16 * text.len();
    parse_inner(text, 0, &mut budget, tags, users)
}

fn find(s: &str, needle: &str, budget: &mut usize) -> Option<usize> {
    let i = s.find(needle);
    *budget = budget.saturating_sub(i.unwrap_or(s.len()));
    i
}

fn target<'a>(s: &'a str, budget: &mut usize) -> Option<(&'a str, String, usize)> {
    let end = find(s, "](", budget)?;
    if end == 0 || s[..end].contains(['\n', '[']) {
        return None;
    }
    let mut depth = 0;
    for (i, c) in s[end + 2..].char_indices() {
        *budget = budget.saturating_sub(1);
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                return Some((&s[..end], link(&s[end + 2..end + 2 + i])?, end + 3 + i));
            }
            ')' => depth -= 1,
            _ if c.is_whitespace() => return None,
            _ => (),
        }
    }
    None
}

fn flush(nodes: &mut Vec<Node>, buf: &mut String) {
    if !buf.is_empty() {
        nodes.push(Node::Text(std::mem::take(buf)));
    }
}

fn parse_inner(
    text: &str,
    depth: usize,
    budget: &mut usize,
    tags: &[crate::mentions::Tag],
    users: &mut Vec<String>,
) -> Option<Vec<Node>> {
    if depth > 8 {
        return None;
    }
    let mut nodes = Vec::new();
    let mut stack: Vec<(&str, usize, Mark)> = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    while i < text.len() {
        if *budget == 0 {
            return None;
        }
        let s = &text[i..];
        let first = s.chars().next()?;
        // Emit selected labels atomically. Formatting in a display name is literal,
        // and mentions swallowed by a code span or a link never notify anyone.
        if first == '@'
            && let Ok(index) = tags.binary_search_by_key(&i, |t| t.range.start)
        {
            let tag = &tags[index];
            flush(&mut nodes, &mut buf);
            let label = text.get(tag.range.clone())?;
            nodes.push(Node::Mark(
                Mark::Link(tag.user.matrix_to_uri().to_string()),
                vec![Node::Text(label.to_owned())],
            ));
            users.push(tag.user.to_string());
            i = tag.range.end;
            continue;
        }
        if first == '\\'
            && let Some(next) = s[1..].chars().next().filter(|c| special(*c))
        {
            if let Some((marker, _)) = MARKERS.iter().find(|(m, _)| s[1..].starts_with(m)) {
                buf.push_str(marker);
                i += 1 + marker.len();
            } else {
                buf.push(next);
                i += 2;
            }
            continue;
        }
        if (i == 0 || text.as_bytes()[i - 1] == b'\n')
            && let Some(rest) = s.strip_prefix("> ")
        {
            let end = rest.find('\n').unwrap_or(rest.len());
            if end > 0 {
                flush(&mut nodes, &mut buf);
                nodes.push(Node::Mark(
                    Mark::Quote,
                    parse_inner(&rest[..end], depth + 1, budget, &[], users)?,
                ));
                i += end + 2;
                continue;
            }
        }
        if first == '`' {
            let fence = if s.starts_with("```") { "```" } else { "`" };
            let tail = &s[fence.len()..];
            let block = fence.len() == 3;
            if let Some(end) = find(tail, fence, budget)
                && end > 0
                && (block || !tail[..end].contains('\n'))
            {
                let mut code = &tail[..end];
                if block
                    && let Some((lang, rest)) = code.split_once('\n')
                    && lang
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '#'))
                {
                    code = rest.strip_suffix('\n').unwrap_or(rest);
                }
                if !code.is_empty() {
                    flush(&mut nodes, &mut buf);
                    nodes.push(Node::Mark(
                        if block { Mark::Pre } else { Mark::Code },
                        vec![Node::Text(code.into())],
                    ));
                    i += 2 * fence.len() + end;
                    continue;
                }
            }
            buf.push_str(fence);
            i += fence.len();
            continue;
        }
        if first == 'h'
            && let Some(url) = super::bare_url(s)
        {
            let end = stack
                .last()
                .and_then(|(m, _, _)| url.strip_suffix(*m))
                .unwrap_or(url);
            buf.push_str(end);
            i += end.len();
            continue;
        }
        if first == '['
            && let Some((label, url, n)) = target(&s[1..], budget)
        {
            flush(&mut nodes, &mut buf);
            nodes.push(Node::Mark(
                Mark::Link(url),
                parse_inner(label, depth + 1, budget, &[], users)?,
            ));
            i += 1 + n;
            continue;
        }
        if let Some((marker, mark)) = MARKERS.iter().find(|(m, _)| s.starts_with(m)) {
            let prev = text[..i].chars().next_back();
            let next = s[marker.len()..].chars().next();
            let inside_word = first == '_'
                && next.is_some_and(char::is_alphanumeric)
                && prev.is_some_and(char::is_alphanumeric);
            if !inside_word
                && prev.is_some_and(|c| !c.is_whitespace())
                && let Some(open) = stack.iter().rposition(|(m, _, _)| m == marker)
            {
                flush(&mut nodes, &mut buf);
                // Unmatched inner markers stay literal, especially inside a spoiler.
                stack.truncate(open + 1);
                let (_, start, style) = stack.pop()?;
                let children = nodes.split_off(start + 1);
                nodes[start] = Node::Mark(style, children);
            } else if !inside_word
                && next.is_some_and(|c| !c.is_whitespace() && c != first)
                && stack.len() < 16
            {
                flush(&mut nodes, &mut buf);
                stack.push((marker, nodes.len(), mark.clone()));
                nodes.push(Node::Text((*marker).into()));
            } else {
                buf.push_str(marker);
            }
            i += marker.len();
            continue;
        }
        buf.push(first);
        i += first.len_utf8();
    }
    flush(&mut nodes, &mut buf);
    Some(nodes)
}
