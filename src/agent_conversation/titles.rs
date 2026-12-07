use serde_json::Value;

/// Conversation names fit on one line. The ellipsis occupies the last character.
pub(super) fn display_title(text: &str) -> Option<String> {
    const WIDTH: usize = 40;
    let mut words = text.split_whitespace();
    let first = words.next()?;
    let rest = words.flat_map(|word| std::iter::once(' ').chain(word.chars()));
    let mut characters = first.chars().chain(rest);
    let mut title: String = characters.by_ref().take(WIDTH).collect();
    if characters.next().is_some() {
        title.pop();
        if title.ends_with(' ') {
            title.pop();
        }
        title.push('…');
    }
    Some(title)
}

/// Return the end of a presentation token. Comparisons such as `x < y` are text.
fn token_length(text: &str) -> Option<usize> {
    if let Some(number) = text.strip_prefix("[Image #") {
        let digits = number.bytes().take_while(u8::is_ascii_digit).count();
        return (digits > 0 && number.as_bytes().get(digits) == Some(&b']'))
            .then_some("[Image #".len() + digits + 1);
    }
    let tag = text.strip_prefix('<')?;
    let name = tag.strip_prefix('/').unwrap_or(tag);
    if !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    // Both endpoints must be on the same line, within a short markup token.
    let end = tag
        .bytes()
        .take(201)
        .position(|c| matches!(c, b'>' | b'\n'))?;
    (tag.as_bytes()[end] == b'>').then_some(end + 2)
}

pub(super) fn prompt_title(text: &str) -> Option<String> {
    if !text.contains(['[', '<']) {
        return display_title(text.trim_start().trim_start_matches('#'));
    }
    let mut rest = text;
    let mut cleaned = String::new();
    while let Some(mark) = rest.find(['[', '<']) {
        cleaned.push_str(&rest[..mark]);
        rest = &rest[mark..];
        if let Some(consumed) = token_length(rest) {
            cleaned.push(' ');
            rest = &rest[consumed..];
        } else {
            cleaned.push(char::from(rest.as_bytes()[0]));
            rest = &rest[1..];
        }
    }
    cleaned.push_str(rest);
    display_title(cleaned.trim_start().trim_start_matches('#'))
}

pub(super) fn user_prompt_in_record(line: &str) -> Option<String> {
    let record: Value = serde_json::from_str(line).ok()?;
    if record["type"] != "user" || record["isMeta"] == true {
        return None;
    }
    let content = &record["message"]["content"];
    let combined;
    let input = if let Some(text) = content.as_str() {
        text
    } else {
        let parts = content.as_array()?;
        if parts.iter().any(|part| part["type"] == "tool_result") {
            return None;
        }
        combined = parts
            .iter()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ");
        &combined
    }
    .trim_start();
    if input.starts_with("Caveat:") || input.starts_with("<local-command") {
        return None;
    }
    if input.starts_with("<command-name>") {
        let (_, arguments) = input.split_once("<command-args>")?;
        return prompt_title(arguments.split_once("</command-args>")?.0);
    }
    prompt_title(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn user_words_win_over_attachments_commands_and_tool_output() {
        let summarize = |parts: Value| {
            user_prompt_in_record(&json!({"type":"user","message":{"content":parts}}).to_string())
        };
        assert_eq!(
            summarize(json!([
                {"type":"image","source":{"type":"base64","data":"AA=="}},
                {"type":"text","text":"## [Image #2] 检查\n<ui>窗格</ui>"}
            ]))
            .as_deref(),
            Some("检查 窗格")
        );
        assert_eq!(
            summarize(json!(
                "<command-name>/review</command-name> <command-args>修复动画</command-args>"
            ))
            .as_deref(),
            Some("修复动画")
        );
        assert_eq!(
            summarize(json!([{"type":"text","text":"internal"},{"type":"tool_result"}])),
            None
        );
        assert_eq!(
            prompt_title("x < 2 and x > 0").as_deref(),
            Some("x < 2 and x > 0")
        );
    }

    #[test]
    fn truncation_counts_characters_and_omits_a_space_before_the_ellipsis() {
        let short = "短".repeat(40);
        assert_eq!(display_title(&short), Some(short));
        let prefix = "🟠".repeat(38);
        assert_eq!(
            display_title(&format!("{prefix} hello")),
            Some(format!("{prefix}…"))
        );
    }
}
