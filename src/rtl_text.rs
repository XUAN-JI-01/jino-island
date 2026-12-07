//! Visual-order text for the capsule's single-line egui painter.
use std::borrow::Cow;
mod unicode;

fn contains(table: &[(u32, u32)], ch: char) -> bool {
    let cp = ch as u32;
    table.get(table.partition_point(|&(_, last)| last < cp)).is_some_and(|&(first, _)| cp >= first)
}

fn right(ch: char) -> bool {
    // Chinese, Japanese and Korean titles take the usual fast path.
    let cp = ch as u32;
    cp >= 0x590 && !(0x2e80..=0xa4cf).contains(&cp) && contains(unicode::RIGHT, ch)
}

pub fn has_rtl(text: &str) -> bool { !text.is_ascii() && text.chars().any(right) }

pub(crate) fn starts_rtl(text: &str) -> bool {
    text.chars().find_map(|ch| {
        if right(ch) { Some(true) } else if ch.is_alphabetic() && !contains(unicode::MARKS, ch) { Some(false) } else { None }
    }).unwrap_or(false)
}

#[derive(Clone, Copy)]
struct Letter<'a> { head: char, marks: &'a str }

struct Letters<'a>(&'a str);
impl<'a> Iterator for Letters<'a> {
    type Item = Letter<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        let mut iter = self.0.char_indices();
        let head = iter.next()?.1;
        let end = iter.find(|(_, ch)| !contains(unicode::MARKS, *ch)).map_or(self.0.len(), |(at, _)| at);
        let (cluster, tail) = self.0.split_at(end);
        self.0 = tail;
        Some(Letter { head, marks: &cluster[head.len_utf8()..] })
    }
}

fn forms(ch: char) -> [u16; 4] {
    // The final Uyghur AE uses the same displayed shape as final HEH.
    if ch == '\u{6d5}' { return [0x6d5, 0xfeea, 0, 0]; }
    let cp = ch as u32;
    if !(0x600..0x900).contains(&cp) { return [0; 4]; }
    unicode::FORMS.binary_search_by_key(&(cp as u16), |&(key, _)| key)
        .ok().map_or([0; 4], |index| unicode::FORMS[index].1)
}

fn extension(ch: char) -> bool { matches!(ch, '\u{640}' | '\u{200d}') }

fn ligature(first: char, second: char) -> Option<u32> {
    if first != 'ل' { return None; }
    match second { 'ا' => Some(0xfefb), 'آ' => Some(0xfef5), 'أ' => Some(0xfef7), 'إ' => Some(0xfef9), _ => None }
}

#[derive(Clone, Copy, PartialEq)]
enum Flow { Left, Right, Number, Neutral }

fn direction(ch: char) -> Flow {
    if right(ch) { Flow::Right }
    else if ch.is_ascii_digit() || contains(unicode::NUMBERS, ch) { Flow::Number }
    else if ch.is_alphabetic() { Flow::Left }
    else { Flow::Neutral }
}

struct Glyph<'a> { head: char, marks: &'a str, tail_marks: &'a str, flow: Flow, level: u8 }

fn shape_line(text: &str) -> Vec<Glyph<'_>> {
    let mut input = Letters(text).peekable();
    let mut sequence = Vec::with_capacity(text.chars().count());
    let mut connects = false;
    while let Some(letter) = input.next() {
        let mut tail_marks = "";
        let ch = letter.head;
        let next = input.peek().map(|letter| letter.head);
        let variants = forms(ch);
        let (displayed, outgoing) = match next.and_then(|n| ligature(ch, n)) {
            Some(first_form) => {
                tail_marks = input.next().unwrap().marks;
                (first_form + u32::from(connects), false)
            }
            None => {
                let incoming = connects && variants[1] != 0;
                let outgoing = variants[2] != 0 && next.is_some_and(|n| extension(n) || forms(n)[1] != 0);
                let form = variants[usize::from(incoming) + 2 * usize::from(outgoing)];
                (if form == 0 { ch as u32 } else { u32::from(form) }, extension(ch) || variants[2] != 0)
            }
        };
        connects = outgoing;
        sequence.push(Glyph { head: char::from_u32(displayed).unwrap_or(ch), marks: letter.marks, tail_marks, flow: direction(ch), level: 0 });
    }
    sequence
}

fn neutral_level(base: u8, left: bool, right: bool) -> u8 {
    if left != right { base } else if left { 1 } else { 2 * base }
}

fn mirrored(ch: char) -> char {
    for (left, right) in [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('«', '»'), ('‹', '›'), ('（', '）'), ('〈', '〉')] {
        if ch == left { return right; }
        if ch == right { return left; }
    }
    ch
}

fn push_line(output: &mut String, text: &str) {
    if !has_rtl(text) { output.push_str(text); return; }
    let base = u8::from(starts_rtl(text));
    let mut glyphs = shape_line(text);
    let mut pending = 0;
    let mut previous_rtl = base != 0;
    let mut letter_rtl = previous_rtl;
    for index in 0..glyphs.len() {
        let flow = glyphs[index].flow;
        if flow == Flow::Neutral { continue; }
        let rhs = flow != Flow::Left;
        let resolved = neutral_level(base, previous_rtl, rhs);
        for gap in &mut glyphs[pending..index] { gap.level = resolved; }
        glyphs[index].level = match flow {
            Flow::Left => 2 * base,
            Flow::Right => 1,
            Flow::Number if base != 0 || letter_rtl => 2,
            _ => 0,
        };
        previous_rtl = rhs;
        if flow != Flow::Number { letter_rtl = rhs; }
        pending = index + 1;
    }
    let trailing = neutral_level(base, previous_rtl, base != 0);
    for gap in &mut glyphs[pending..] { gap.level = trailing; }
    for blank in glyphs.iter_mut().rev().take_while(|g| g.head.is_whitespace()) { blank.level = base; }
    for depth in [2, 1] {
        for run in glyphs.split_mut(|glyph| glyph.level < depth) { run.reverse(); }
    }
    for glyph in glyphs {
        output.push(if glyph.level == 1 { mirrored(glyph.head) } else { glyph.head });
        output.push_str(glyph.marks);
        output.push_str(glyph.tail_marks);
    }
}

#[cfg(test)]
pub(crate) static BYPASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn use_native_order(text: &str) -> bool {
    #[cfg(test)]
    if BYPASS.load(std::sync::atomic::Ordering::Relaxed) { return true; }
    !has_rtl(text)
}

pub fn display(text: &str) -> Cow<'_, str> {
    if use_native_order(text) { return Cow::Borrowed(text); }
    let mut visual = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 { visual.push('\n'); }
        push_line(&mut visual, line);
    }
    Cow::Owned(visual)
}

pub fn display_wrapped(text: &str, max_width: f32, width: impl Fn(&str) -> f32) -> Cow<'_, str> {
    if use_native_order(text) { return Cow::Borrowed(text); }
    let mut result = String::with_capacity(text.len());
    let mut line = String::new();
    let mut visual = String::new();
    for (index, paragraph) in text.split('\n').enumerate() {
        if index > 0 { result.push('\n'); }
        line.clear();
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let end = line.len();
            if end != 0 { line.push(' '); }
            line.push_str(word);
            if end == 0 { continue; }
            visual.clear();
            push_line(&mut visual, &line);
            if width(&visual) > max_width {
                push_line(&mut result, &line[..end]);
                result.push('\n');
                line.clear();
                line.push_str(word);
            }
        }
        push_line(&mut result, &line);
    }
    Cow::Owned(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<u32> { text.chars().map(|c| c as u32).collect() }

    #[test]
    fn text_without_arabic_script_is_untouched() {
        for text in ["晴天 - 周杰伦", "Hello (World) 123", "사랑해", "བཀྲ་ཤིས་བདེ་ལེགས།", ""] {
            assert!(matches!(display(text), Cow::Borrowed(_)), "{text}");
        }
    }

    #[test]
    fn uyghur_letters_join_and_read_right_to_left() {
        // سىنى（你）：س 词首、ى 词中（维语专用形式）、ن 词中、ى 词尾；显示顺序从右往左，所以倒过来。
        let shown = display("سىنى");
        assert_eq!(codes(&shown), vec![0xFEF0, 0xFEE8, 0xFBE9, 0xFEB3]);
        // ئۈ：ئ 词首，ۈ 只向右连，取词尾形式。
        assert_eq!(codes(&display("ئۈ")), vec![0xFBDC, 0xFE8B]);
        // 只向右连的字母后面另起：دا → د 独立、ا 独立。
        assert_eq!(codes(&display("دا")), vec![0xFE8D, 0xFEA9]);
    }

    #[test]
    fn lam_alef_becomes_one_ligature() {
        assert_eq!(codes(&display("لا")), vec![0xFEFB]);
        // 前面有相连的字母时用词尾合体形式：بلا → ب 词首 + لا 词尾合体。
        assert_eq!(codes(&display("بلا")), vec![0xFEFC, 0xFE91]);
    }

    #[test]
    fn words_keep_their_order_from_right_to_left() {
        // 两个词：第一个词显示在右边。
        let shown: Vec<char> = display("سىز مەن").chars().collect();
        let space = shown.iter().position(|c| *c == ' ').unwrap();
        // مەن 的 ن 在只向右连的 ە 之后，是独立形式，显示在最左边；سىز 的 س 是词首，显示在最右边。
        assert_eq!(shown[0] as u32, 0xFEE5);
        assert_eq!(*shown.last().unwrap() as u32, 0xFEB3);
        assert!(space > 0 && space < shown.len() - 1);
    }

    #[test]
    fn numbers_and_latin_stay_left_to_right_inside_uyghur() {
        let shown = display("ناخشا 2024 Song");
        assert!(shown.contains("2024"), "数字保持从左往右：{shown}");
        assert!(shown.contains("Song"), "英文保持从左往右：{shown}");
        // 段落从右往左：英文在数字左边，维语词在最右边。
        let song = shown.find("Song").unwrap();
        let year = shown.find("2024").unwrap();
        assert!(song < year, "{shown}");
    }

    #[test]
    fn brackets_are_mirrored_in_right_to_left_text() {
        // 阅读顺序「歌名（歌词）」从右往左显示：括号内容在左侧，镜像后最左边是「(」、括号内容右边是「)」。
        let shown = display("ناخشا (سۆز)");
        let open = shown.find('(').unwrap();
        let close = shown.find(')').unwrap();
        assert_eq!(open, 0, "{shown}");
        assert!(close > open && shown[close..].contains(' '), "括号闭合在维语词之前：{shown}");
    }

    #[test]
    fn chinese_line_with_an_uyghur_word_keeps_chinese_order() {
        let shown = display("歌曲 ناخشا 好听");
        assert!(shown.starts_with("歌曲 ") && shown.ends_with(" 好听"), "段落以中文开头时仍从左往右：{shown}");
    }

    #[test]
    fn truncation_ellipsis_ends_up_on_the_left() {
        // 截断按阅读顺序在末尾加省略号；从右往左显示时，阅读的末尾在最左边。
        let shown = display("سۆيگۈ دېگەن شۇنداق…");
        assert!(shown.starts_with('…'), "{shown}");
    }

    #[test]
    fn marks_stay_with_their_letter() {
        // بَ：注音符号紧跟在字母后面，反转后也不能跑到另一个字母上。
        let shown: Vec<char> = display("بَت").chars().collect();
        let mark = shown.iter().position(|c| *c == '\u{064E}').unwrap();
        assert_eq!(shown[mark - 1] as u32, 0xFE91, "符号紧跟在 ب 后面：{shown:?}");
    }

    #[test]
    fn wrapping_splits_by_reading_order_before_reversing() {
        // 每个词算 10 宽，一行最多 25：前两个词一行、第三个词下一行。
        let width = |s: &str| s.split(' ').count() as f32 * 10.0;
        let shown = display_wrapped("بىر ئىككى ئۈچ", 25.0, width);
        let lines: Vec<&str> = shown.split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], display("بىر ئىككى"), "第一行是句子开头的两个词");
        assert_eq!(lines[1], display("ئۈچ"));
        assert!(matches!(display_wrapped("中文歌词", 10.0, width), Cow::Borrowed(_)));
    }
}
