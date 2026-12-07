//! Text for the one-line notification and for deciding if a completed turn needs attention.
//! The conversation reader always receives the original message.

fn block_text(line: &str) -> &str {
    let mut text = line.trim();
    while let Some(rest) = text.strip_prefix('>') {
        text = rest.trim_start();
    }
    let marker_end = text.find(char::is_whitespace).unwrap_or(text.len());
    let marker = &text[..marker_end];
    let heading = (1..=6).contains(&marker.len()) && marker.bytes().all(|b| b == b'#');
    let numbered = marker
        .strip_suffix(['.', ')'])
        .is_some_and(|n| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
    if heading || numbered || matches!(marker, "*" | "-" | "+") {
        text[marker_end..].trim_start()
    } else {
        text
    }
}

fn fence(line: &str) -> Option<(char, usize)> {
    let line = line.trim_start();
    let mark = line.chars().next()?;
    if !matches!(mark, '`' | '~') {
        return None;
    }
    let width = line.chars().take_while(|&c| c == mark).count();
    (width >= 3).then_some((mark, width))
}

fn inline(text: &str, out: &mut String, depth: usize) {
    if depth == 6 {
        out.push_str(text);
        return;
    }
    let mut pos = 0;
    while pos < text.len() {
        let rest = &text[pos..];
        let n = rest
            .find(['\\', '`', '*', '_', '~', '[', '!'])
            .unwrap_or(rest.len());
        if n != 0 {
            out.push_str(&rest[..n]);
            pos += n;
            continue;
        }
        let mark = rest.as_bytes()[0];
        // Backslash escapes only Markdown punctuation, never a path component.
        if mark == b'\\' && rest.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation) {
            out.push(rest.as_bytes()[1] as char);
            pos += 2;
            continue;
        }
        let bracket = usize::from(rest.starts_with("!["));
        if rest[bracket..].starts_with('[') {
            let inner = &rest[bracket + 1..];
            if let Some(stop) = inner.find(['[', ']']) {
                if let Some(target) = inner[stop..].strip_prefix("](") {
                    let caption = &inner[..stop];
                    let mut parentheses = 1usize;
                    let close = target.char_indices().find(|&(_, c)| {
                        match c {
                            '(' => parentheses += 1,
                            ')' => parentheses -= 1,
                            _ => {}
                        }
                        parentheses == 0
                    });
                    if let Some((end, _)) = close {
                        inline(caption, out, depth + 1);
                        pos += bracket + 1 + caption.len() + 2 + end + 1;
                        continue;
                    }
                }
            }
        }
        if matches!(mark, b'`' | b'*' | b'_' | b'~') {
            let run = rest.bytes().take_while(|&b| b == mark).count();
            let delim = &rest[..run];
            let body = &rest[run..];
            let embedded_underscore =
                mark == b'_' && text[..pos].ends_with(|c: char| c.is_ascii_alphanumeric());
            if !embedded_underscore
                && (mark != b'~' || run == 2)
                && (mark == b'`' || !body.starts_with(char::is_whitespace))
            {
                if let Some(end) = body.find(delim) {
                    let inside = &body[..end];
                    if !inside.is_empty()
                        && (mark == b'`' || !inside.ends_with(char::is_whitespace))
                    {
                        if mark == b'`' {
                            out.push_str(inside);
                        } else {
                            inline(inside, out, depth + 1);
                        }
                        pos += run + end + run;
                        continue;
                    }
                }
            }
            out.push_str(delim);
            pos += run;
        } else {
            out.push(mark as char);
            pos += 1;
        }
    }
}

pub(super) fn plain_text(message: &str) -> String {
    let mut lines = Vec::new();
    let mut in_code = None;
    for line in message.lines() {
        if let Some((mark, length)) = in_code {
            if fence(line).is_some_and(|(c, n)| c == mark && n >= length && line.trim().len() == n)
            {
                in_code = None;
            } else {
                lines.push(line.to_owned());
            }
            continue;
        }
        if let Some(opener) = fence(line) {
            in_code = Some(opener);
            continue;
        }
        let text = block_text(line);
        let mut result = String::new();
        if text.starts_with('|') && text.ends_with('|') && text.len() > 1 {
            let cells: Vec<_> = text[1..text.len() - 1].split('|').map(str::trim).collect();
            if cells.iter().all(|cell| {
                let rule = cell.trim_matches(':');
                rule.len() >= 3 && rule.bytes().all(|b| b == b'-')
            }) {
                continue;
            }
            for (i, cell) in cells.into_iter().enumerate() {
                if i != 0 {
                    result.push_str("  ");
                }
                inline(cell, &mut result, 0);
            }
        } else {
            inline(text, &mut result, 0);
        }
        lines.push(result);
    }
    lines.join("\n")
}

pub(super) fn needs_answer(plain: &str) -> bool {
    // A completed task sometimes quotes an earlier question. Only its closing paragraph counts.
    let ending = plain.trim_end().rsplit("\n\n").next().unwrap_or("");
    const CLOSING: &[char] = &['\'', '"', '’', '”', '」', '』', ')', '）', ']', '】', '_', '*'];
    ending.lines().any(|line| {
        if line.contains('？') || line.contains("同意的话") || line.contains("要的话") {
            return true;
        }
        for (index, _) in line.match_indices('?') {
            if index == 0 {
                continue;
            }
            let after = line[index + 1..].trim_start_matches(CLOSING);
            if after.chars().next().is_none_or(|c| c.is_whitespace() || !c.is_ascii()) {
                return true;
            }
        }
        line.split(['。', '；', '！', '!'])
            .any(|sentence| sentence.trim().trim_end_matches(CLOSING).ends_with('吗'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_preserves_text_and_literal_punctuation() {
        let text="## 结果\n- **打开** [清单](https://example.org/m(2))\n> 文件 `my_dir/a_b` 与 a * b\n| 日期 | 事项 |\n|:---|---:|\n| 周五 | 设计评审 |";
        assert_eq!(
            plain_text(text),
            "结果\n打开 清单\n文件 my_dir/a_b 与 a * b\n日期  事项\n周五  设计评审"
        );
        assert_eq!(
            plain_text("~~~js\nconst k = '**原样**';\n~~~\n2026. 年"),
            "const k = '**原样**';\n2026. 年"
        );
    }

    #[test]
    fn only_the_closing_paragraph_requests_input() {
        assert!(!needs_answer("继续吗？\n\n已经收好。"));
        assert!(needs_answer("已生成。\n\n现在要打开吗？也可以稍后继续。"));
        assert!(needs_answer("Should we open this?"));
        assert!(needs_answer("用第一种方式可以吗。"));
        assert!(needs_answer("可以开始吗。确认后我就继续。"));
        assert!(needs_answer("Ready?】 可以现在回答。"));
        assert!(!needs_answer("这些记录解释了为什么。"));
        assert!(!needs_answer(
            "资料在 https://example.org/search?q=1 ，读取 foo?.bar 即可。"
        ));
    }
}
