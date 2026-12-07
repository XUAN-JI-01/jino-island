//! Produces text runs for the native mail reader. HTML never enters a browser.
mod html;
use crate::mail;
use html::Token;
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Body,
    Title,
    Heading,
    Quote,
    Bullet,
    Numbered,
    Divider,
    Gap,
}
#[derive(Clone, Debug)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
    pub rich: bool,
}
fn noisy(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
    )
}
fn entity(s: &str) -> Option<char> {
    let c = if let Some(n) = s.strip_prefix('#') {
        let n = if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
            u32::from_str_radix(h, 16).ok()?
        } else {
            n.parse().ok()?
        };
        char::from_u32(n)?
    } else {
        match s {
            "amp" => '&',
            "gt" => '>',
            "lt" => '<',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
            "hellip" => '…',
            "mdash" => '—',
            "ndash" => '–',
            "bull" | "middot" => '·',
            "reg" => '®',
            "copy" => '©',
            "zwj" => '\u{200d}',
            "zwnj" => '\u{200c}',
            "shy" => '\u{00ad}',
            _ => return None,
        }
    };
    Some(match c {
        '\u{a0}' | '\u{2002}' | '\u{2003}' | '\u{2009}' => ' ',
        '•' => '·',
        _ => c,
    })
}
pub(crate) fn decode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut iter = input.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let suffix = &input[i + 1..];
        let length = suffix
            .bytes()
            .take(12)
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
            .count();
        if suffix.as_bytes().get(length) == Some(&b';') {
            if let Some(ch) = entity(&suffix[..length]) {
                out.push(ch);
                while iter.next_if(|(pos, _)| *pos <= i + length + 1).is_some() {}
                continue;
            }
        }
        out.push('&');
    }
    out
}
pub(crate) fn visible_html(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    html::visible(html, |_, raw| output.push_str(raw));
    output
}
fn normalized(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars().filter(|&c| !noisy(c)) {
        if c.is_whitespace() {
            gap = !out.is_empty();
            continue;
        }
        if gap {
            out.push(' ');
            gap = false
        }
        out.push(c);
    }
    out
}
fn block(n: &str) -> bool {
    matches!(
        n,
        "p" | "div"
            | "section"
            | "article"
            | "br"
            | "header"
            | "footer"
            | "hr"
            | "li"
            | "tr"
            | "blockquote"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}
pub(crate) fn anchor_links(markup: &str, mut visit: impl FnMut(&str, &str)) {
    let mut anchor: Option<(String, String)> = None;
    html::visible(markup, |token, _| match token {
        Token::Open(tag, attrs) if tag.eq_ignore_ascii_case("a") => {
            anchor = html::attr(attrs, "href").map(|raw| (decode(raw), String::new()));
        }
        Token::Text(text) => {
            if let Some((_, label)) = &mut anchor {
                label.push_str(&decode(text));
            }
        }
        Token::Close(tag) if tag.eq_ignore_ascii_case("a") => {
            if let Some((target, label)) = anchor.take() {
                visit(&target, &normalized(&label));
            }
        }
        _ => {}
    });
}

pub(crate) fn plain_html(html: &str) -> String {
    let mut text = String::new();
    html::visible(html, |token, _| match token {
        Token::Text(s) => text.push_str(&decode(s)),
        Token::Open(n, _) | Token::Close(n) if block(&n.to_ascii_lowercase()) => text.push('\n'),
        _ => {}
    });
    let mut out = String::new();
    for line in text.lines() {
        let line = normalized(line);
        if !line.is_empty() {
            out.push_str(&line);
            out.push('\n')
        }
    }
    out
}
pub(crate) fn emphasized_html(html: &str) -> Vec<String> {
    let mut tags = Vec::<String>::new();
    let mut temp = String::new();
    let mut snippets = Vec::new();
    html::visible(html, |t, _| match t {
        Token::Open(n, attrs)
            if html::emph(&n.to_ascii_lowercase(), attrs)
                || !tags.is_empty() && n.eq_ignore_ascii_case(tags.last().unwrap()) =>
        {
            tags.push(n.to_owned())
        }
        Token::Text(s) if !tags.is_empty() => temp.push_str(&decode(s)),
        Token::Close(n) if tags.last().is_some_and(|tag| tag.eq_ignore_ascii_case(n)) => {
            tags.pop();
            if tags.is_empty() {
                let fragment = normalized(&temp);
                if !fragment.is_empty() {
                    snippets.push(fragment)
                }
                temp.clear();
            }
        }
        _ => {}
    });
    snippets
}
fn plain(text: &str) -> Vec<Line> {
    let mut result = Vec::<Line>::new();
    let mut space = false;
    for raw in text.lines() {
        let clean: String = raw.chars().filter(|&c| !noisy(c)).collect();
        let s = clean.trim();
        if s.is_empty() {
            space = true;
            continue;
        }
        let (kind, body) = if s == "---" {
            (Kind::Divider, "")
        } else if let Some((prefix, tail)) = s.split_once(' ') {
            match prefix {
                "•" => (Kind::Bullet, tail),
                ">" => (Kind::Quote, tail),
                "#" => (Kind::Title, tail),
                "##" => (Kind::Heading, tail),
                _ if prefix.strip_suffix('.').is_some_and(|n| {
                    (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
                }) =>
                {
                    (Kind::Numbered, s)
                }
                _ => (Kind::Body, s),
            }
        } else {
            (Kind::Body, s)
        };
        if kind == Kind::Divider {
            if result.is_empty() || result.last().is_some_and(|l| l.kind == kind) {
                continue;
            }
        } else if space
            && result.last().is_some_and(|l| {
                l.kind != Kind::Divider
                    && !(l.kind == kind && matches!(kind, Kind::Bullet | Kind::Numbered))
            })
        {
            result.push(Line {
                kind: Kind::Gap,
                text: String::new(),
                rich: false,
            })
        }
        result.push(Line {
            kind,
            text: body.trim().into(),
            rich: false,
        });
        space = false;
    }
    result
}
struct Table {
    layout: bool,
    cells: usize,
}
#[derive(Default)]
struct Blocks {
    out: Vec<Line>,
    buffer: String,
    kind: Option<Kind>,
    bold: usize,
    marked: bool,
    tables: Vec<Table>,
    lists: Vec<Option<u32>>,
}
impl Blocks {
    fn flush(&mut self) {
        let s = normalized(&self.buffer);
        if !s.is_empty() && s != "**" {
            self.out.push(Line {
                kind: self.kind.unwrap_or(Kind::Body),
                text: s,
                rich: self.marked,
            })
        }
        self.buffer.clear();
        self.marked = false;
    }
    fn emphasis(&mut self, enter: bool) {
        if enter {
            if self.bold == 0 {
                self.buffer.push_str("**");
                self.marked = true
            }
            self.bold += 1;
        } else if self.bold > 0 {
            self.bold -= 1;
            if self.bold == 0 {
                self.buffer.push_str("**");
                self.marked = true
            }
        }
    }
    fn open(&mut self, n: &str, attrs: &str) {
        if matches!(n, "td" | "th") {
            if let Some(table) = self.tables.last_mut() {
                if !table.layout && table.cells > 0 {
                    self.buffer.push_str(" · ")
                }
                table.cells += 1;
            }
            if n == "th" {
                self.emphasis(true)
            }
            return;
        }
        match n {
            "strong" | "b" => self.emphasis(true),
            "table" => {
                self.flush();
                self.tables.push(Table {
                    layout: html::layout_table(attrs),
                    cells: 0,
                });
            }
            "ol" | "ul" => {
                self.flush();
                self.lists.push((n == "ol").then_some(0));
            }
            "img" => {
                if let Some(alt) = html::attr(attrs, "alt") {
                    let alt = normalized(&decode(alt));
                    if alt.chars().count() > 1
                        && !matches!(
                            alt.to_ascii_lowercase().as_str(),
                            "icon"
                                | "logo"
                                | "pixel"
                                | "spacer"
                                | "banner"
                                | "avatar"
                                | "image"
                                | "图片"
                                | "图标"
                                | "头像"
                                | "配图"
                        )
                    {
                        self.buffer.push_str(&format!("[图片：{alt}]"))
                    }
                }
            }
            name if block(name) => {
                self.flush();
                self.kind = Some(match n {
                    "h1" | "h2" => Kind::Title,
                    "h3" | "h4" | "h5" | "h6" => Kind::Heading,
                    "blockquote" => Kind::Quote,
                    "li" => {
                        if let Some(Some(seq)) = self.lists.last_mut() {
                            *seq = seq.saturating_add(1);
                            self.buffer.push_str(&format!("{seq}. "));
                            Kind::Numbered
                        } else {
                            Kind::Bullet
                        }
                    }
                    "hr" => {
                        if !self.out.is_empty()
                            && !self.out.last().is_some_and(|l| l.kind == Kind::Divider)
                        {
                            self.out.push(Line {
                                kind: Kind::Divider,
                                text: String::new(),
                                rich: false,
                            })
                        }
                        Kind::Body
                    }
                    "tr" => {
                        if let Some(table) = self.tables.last_mut() {
                            table.cells = 0
                        };
                        Kind::Body
                    }
                    _ => Kind::Body,
                });
            }
            _ => {}
        }
    }
    fn close(&mut self, n: &str) {
        match n {
            "th" | "td" => {
                if n == "th" {
                    self.emphasis(false)
                }
                if self.tables.last().is_some_and(|t| t.layout) {
                    self.flush()
                }
            }
            "b" | "strong" => self.emphasis(false),
            "table" => {
                self.flush();
                self.tables.pop();
            }
            "ol" | "ul" => {
                self.flush();
                self.lists.pop();
            }
            k if block(k) => {
                self.flush();
                self.kind = None;
            }
            _ => {}
        }
    }
}
pub fn lines(html: &str, text: &str) -> Vec<Line> {
    let mut doc = Blocks::default();
    if !html.is_empty() {
        html::visible(html, |t, _| match t {
            Token::Open(n, at) => doc.open(&n.to_ascii_lowercase(), at),
            Token::Close(n) => doc.close(&n.to_ascii_lowercase()),
            Token::Text(s) => doc.buffer.push_str(&decode(s)),
        });
        doc.flush();
    }
    if doc.out.is_empty() {
        return plain(text);
    }
    // Avoid building a second layout for common multipart messages whose plain
    // representation cannot possibly contain twice as much visible text.
    let rich_len: usize = doc.out.iter().map(|r| r.text.chars().count()).sum();
    if rich_len.saturating_mul(2) < text.len() {
        let fallback = plain(text);
        if rich_len.saturating_mul(2) < fallback.iter().map(|r| r.text.chars().count()).sum() {
            return fallback;
        }
    }
    doc.out
}
pub fn item_lines(item: &mail::Item) -> Vec<Line> {
    lines(&item.html, &item.summary)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_markup_disappears_from_reader_text_and_emphasis() {
        let mail = r#"<div hidden><strong>private</strong></div><p><b>Shown</b> &amp; safe</p>"#;
        assert_eq!(emphasized_html(mail), ["Shown"]);
        assert_eq!(plain_html(mail), "Shown & safe\n");
        assert_eq!(lines(mail, "")[0].text, "**Shown** & safe");
    }
}
