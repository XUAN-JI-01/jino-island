const APP_IDENTITIES: [&str; 2] = ["AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", "AppleMusic.exe"];

pub(super) fn is_source(id: &str) -> bool {
    APP_IDENTITIES.iter().any(|candidate| id.eq_ignore_ascii_case(candidate))
}

/// Apple Music sometimes places the album after the artist in the same media field.
pub(super) fn metadata(mut artist: String, album: String) -> (String, String) {
    let Some(boundary) = artist.find(" — ") else { return (artist, album) };
    let credit = artist[..boundary].trim();
    let title = artist[boundary + " — ".len()..].trim();
    let supplied = album.trim();
    if credit.is_empty() || title.is_empty() || (!supplied.is_empty() && supplied != title) {
        return (artist, album);
    }
    let album = if supplied.is_empty() { title.to_owned() } else { album };
    let trim_start = artist[..boundary].len() - artist[..boundary].trim_start().len();
    let trim_end = trim_start + credit.len();
    artist.truncate(trim_end);
    artist.drain(..trim_start);
    (artist, album)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/apple_music.rs"));
