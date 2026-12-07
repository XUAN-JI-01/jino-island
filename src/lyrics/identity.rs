//! Match the recording and its credited performers before using an external lyric.
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn artist_set(artist: &str) -> Vec<String> {
    let mut credits: Vec<_> = artist
        .split(&['/', '、', ',', '，', '&', ';', '；'][..])
        .map(normalized)
        .filter(|s| !s.is_empty())
        .collect();
    credits.sort_unstable();
    credits.dedup();
    credits
}

pub(super) fn clean_title(track: &str) -> String {
    static MEDIA_LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)[(（\[【]\s*(official\s+(music\s+)?(video|audio)|lyric(\s+video|s)?)\s*[)）\]】]",
        )
        .unwrap()
    });
    MEDIA_LABEL
        .replace_all(track, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn bare_title(title: &str) -> String {
    const WRAPPERS: [(char, char); 4] = [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')];
    let mut title = title.trim();
    loop {
        let original = title;
        for (open, close) in WRAPPERS {
            if matches!(open, '[' | '【') && title.starts_with(open) {
                if let Some((_, rest)) = title.split_once(close) {
                    if !rest.trim().is_empty() {
                        title = rest.trim();
                    }
                }
            }
            if let Some(body) = title.strip_suffix(close) {
                if let Some((leading, inside)) = body.rsplit_once(open) {
                    if !leading.trim().is_empty() && !inside.contains(close) {
                        title = leading.trim();
                    }
                }
            }
        }
        if original == title {
            return title.to_owned();
        }
    }
}

pub(crate) fn split_title_artist(title: &str) -> Option<(String, String)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = title.split_once(sep) {
            let (left, right) = (left.trim(), right.trim());
            if !left.is_empty() && !right.is_empty() && !right.contains(sep) {
                return Some((left.into(), right.into()));
            }
        }
    }
    None
}

fn split_feature(value: &str) -> (&str, &str) {
    static FEATURE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:featuring|feat|ft)(?:\.\s*|\s+)(?P<guest>[^()（）\[\]]+)[)）\]]?\s*$")
            .unwrap()
    });
    let Some(m) = FEATURE.captures(value) else {
        return (value.trim(), "");
    };
    let title = value[..m.get(0).unwrap().start()].trim_end_matches([' ', '(', '（', '[']);
    (title, m.name("guest").unwrap().as_str().trim())
}

pub(super) fn song_identity(title: &str, artist: &str) -> (String, Vec<String>) {
    let title = clean_title(title);
    let (title, guest) = split_feature(&title);
    let (lead, extra) = split_feature(artist);
    let artists = if artist.trim().is_empty() {
        Vec::new()
    } else {
        artist_set(&[lead, extra, guest].join("/"))
    };
    (normalized(title), artists)
}

pub(super) fn terms(title: &str, artist: &str) -> (String, String) {
    (
        split_feature(&clean_title(title)).0.to_owned(),
        split_feature(artist).0.to_owned(),
    )
}

pub(crate) fn song_relation(
    first: &str,
    performers: &str,
    second: &str,
    others: &str,
) -> Option<bool> {
    let (a, credits) = song_identity(first, performers);
    let (b, alternative) = song_identity(second, others);
    if a.is_empty() || a != b {
        return None;
    }
    if credits.is_empty() || alternative.is_empty() || credits == alternative {
        return Some(true);
    }
    let (short, long) = if credits.len() <= alternative.len() {
        (&credits, &alternative)
    } else {
        (&alternative, &credits)
    };
    short
        .iter()
        .all(|name| long.binary_search(name).is_ok())
        .then_some(false)
}

pub(crate) fn same_song(first: &str, performers: &str, second: &str, others: &str) -> bool {
    song_relation(first, performers, second, others) == Some(true)
}

// Lower scores win. The lead-only match is used only if the catalogue has no complete credit match.
pub(super) fn match_tier(
    played: &(String, Vec<String>),
    title: &str,
    artist: &str,
    allow_extra: bool,
) -> Option<bool> {
    let candidate = song_identity(title, artist);
    if played.0 != candidate.0 || played.1.is_empty() {
        return None;
    }
    if played.1 == candidate.1 {
        return Some(false);
    }
    (allow_extra && played.1.len() == 1 && candidate.1.contains(&played.1[0])).then_some(true)
}

pub(super) fn allow_extra(title: &str) -> bool {
    split_feature(&clean_title(title)).1.is_empty()
}
