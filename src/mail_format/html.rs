//! A streaming, non-rendering reader for e-mail markup. Never resolves images or links.
#[derive(Copy, Clone)]
pub(super) enum Token<'a> {
    Text(&'a str),
    Open(&'a str, &'a str),
    Close(&'a str),
}
fn tag_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_')
}
fn take_while(s: &str, accept: impl Fn(u8) -> bool) -> (&str, &str) {
    let end = s.bytes().take_while(|&b| accept(b)).count();
    s.split_at(end)
}
pub(super) fn attr<'a>(mut text: &'a str, wanted: &str) -> Option<&'a str> {
    loop {
        text = text.trim_start();
        if text.is_empty() || text.starts_with('/') {
            return None;
        }
        let (key, rest) = take_while(text, tag_byte);
        if key.is_empty() {
            text = &text[text.chars().next()?.len_utf8()..];
            continue;
        }
        text = rest.trim_start();
        let mut value = "";
        if let Some(rest) = text.strip_prefix('=') {
            text = rest.trim_start();
            if let Some(q @ ('"' | '\'')) = text.chars().next() {
                let remainder = &text[1..];
                let i = remainder.find(q).unwrap_or(remainder.len());
                value = &remainder[..i];
                text = remainder.get(i + 1..).unwrap_or("");
            } else {
                let i = text.find(char::is_whitespace).unwrap_or(text.len());
                (value, text) = text.split_at(i)
            }
        }
        if key.eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
    }
}
fn style<'a>(attr_text: &'a str, property: &str) -> Option<&'a str> {
    attr(attr_text, "style")?
        .split(';')
        .filter_map(|pair| pair.split_once(':'))
        .find_map(|(key, val)| {
            key.trim()
                .eq_ignore_ascii_case(property)
                .then(|| val.trim())
        })
}
fn css_is(attrs: &str, property: &str, value: &str) -> bool {
    style(attrs, property).is_some_and(|v| {
        v.split('!')
            .next()
            .unwrap_or(v)
            .trim()
            .eq_ignore_ascii_case(value)
    })
}
fn void(n: &str) -> bool {
    matches!(
        n,
        "br" | "img"
            | "hr"
            | "meta"
            | "area"
            | "base"
            | "col"
            | "embed"
            | "input"
            | "link"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
fn contents_hidden(n: &str, attrs: &str) -> bool {
    matches!(n, "script" | "style" | "head" | "template" | "noscript")
        || attr(attrs, "hidden").is_some()
        || css_is(attrs, "display", "none")
        || css_is(attrs, "visibility", "hidden")
        || css_is(attrs, "mso-hide", "all")
}
pub(super) fn layout_table(attrs: &str) -> bool {
    if attr(attrs, "role")
        .is_some_and(|v| v.eq_ignore_ascii_case("presentation") || v.eq_ignore_ascii_case("none"))
    {
        return true;
    }
    let border = attr(attrs, "border")
        .or_else(|| style(attrs, "border"))
        .and_then(|v| v.trim().bytes().next())
        .is_some_and(|b| (b'1'..=b'9').contains(&b));
    !border && [attr(attrs, "cellpadding"), attr(attrs, "cellspacing")].contains(&Some("0"))
}
pub(super) fn emph(n: &str, attrs: &str) -> bool {
    matches!(n, "strong" | "b" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
        || n == "span"
            && style(attrs, "font-size")
                .and_then(|s| s.strip_suffix("px"))
                .and_then(|s| s.trim().parse::<f32>().ok())
                .is_some_and(|n| n >= 20.)
}
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = 0;
    for (i, b) in s.bytes().enumerate().skip(1) {
        if quote != 0 {
            if b == quote {
                quote = 0
            }
        } else if matches!(b, b'"' | b'\'') {
            quote = b
        } else if b == b'>' {
            return Some(i + 1);
        }
    }
    None
}
pub(super) fn visible<'a>(mut rest: &'a str, mut emit: impl FnMut(Token<'a>, &'a str)) {
    let mut hidden: Vec<&str> = vec![];
    while !rest.is_empty() {
        let next = rest.find('<').unwrap_or(rest.len());
        if next != 0 {
            let (s, tail) = rest.split_at(next);
            if hidden.is_empty() {
                emit(Token::Text(s), s)
            }
            rest = tail;
            continue;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |i| &comment[i + 3..]);
            continue;
        }
        let inner = rest[1..].trim_start();
        let closing = inner.starts_with('/');
        let inner = inner.trim_start_matches('/').trim_start();
        if inner.starts_with('!') || inner.starts_with('?') {
            rest = tag_end(rest).map_or("", |i| &rest[i..]);
            continue;
        }
        if !inner
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        {
            if hidden.is_empty() {
                emit(Token::Text(&rest[..1]), &rest[..1])
            }
            rest = &rest[1..];
            continue;
        }
        let Some(end) = tag_end(rest) else {
            if hidden.is_empty() {
                emit(Token::Text(rest), rest)
            }
            break;
        };
        let (raw, tail) = rest.split_at(end);
        rest = tail;
        let content = raw[1..raw.len() - 1]
            .trim()
            .trim_start_matches('/')
            .trim_start();
        let (name, attrs) = take_while(content, tag_byte);
        let lower = name.to_ascii_lowercase();
        if !closing
            && !attrs.trim_end().ends_with('/')
            && matches!(lower.as_str(), "script" | "style")
        {
            let marker = format!("</{lower}");
            if let Some(i) = rest
                .as_bytes()
                .windows(marker.len())
                .position(|w| w.eq_ignore_ascii_case(marker.as_bytes()))
            {
                let close = &rest[i..];
                rest = tag_end(close).map_or("", |n| &close[n..]);
            } else {
                rest = "";
            }
            continue;
        }
        if closing {
            if hidden.is_empty() {
                emit(Token::Close(name), raw)
            } else if let Some(i) = hidden.iter().rposition(|x| name.eq_ignore_ascii_case(x)) {
                hidden.truncate(i)
            }
        } else {
            let skip = !hidden.is_empty() || contents_hidden(&lower, attrs);
            if !skip {
                emit(Token::Open(name, attrs), raw)
            }
            if !attrs.trim_end().ends_with('/') && !void(&lower) && skip {
                hidden.push(name)
            }
        }
    }
}
