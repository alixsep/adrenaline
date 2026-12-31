use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use crate::files::safe_filename;

/// In bytes. Drives allow 255 for the whole name.
const LONGEST_STEM: usize = 240;

pub fn file_stem(artists: &[String], title: &str) -> Option<String> {
    if artists.is_empty() || title.trim().is_empty() {
        return None;
    }
    let stem = format!(
        "{} - {}",
        safe_filename(&artists.join(", ")),
        safe_filename(title.trim())
    );
    Some(shortened(&stem, LONGEST_STEM))
}

pub fn file_stem_with_album(artists: &[String], title: &str, album: &str) -> Option<String> {
    let stem = file_stem(artists, title)?;
    match album.trim() {
        "" => Some(stem),
        album => {
            let ending = shortened(
                &format!(" (from {}", safe_filename(album)),
                LONGEST_STEM / 2,
            );
            let stem = shortened(&stem, LONGEST_STEM - ending.len());
            Some(format!("{stem}{ending})"))
        }
    }
}

fn shortened(text: &str, longest: usize) -> String {
    text[..text.floor_char_boundary(longest)]
        .trim_end()
        .to_owned()
}

/// The artists and the title in names like "01. Artist - Title".
pub fn artist_and_title(stem: &str) -> Option<(&str, &str)> {
    static TRACK_NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:\d{1,3}\s*[.)]\s*|\d{1,3}\s+-\s+|0\d\s+)").unwrap());
    let start = TRACK_NUMBER.find(stem).map_or(0, |number| number.end());
    stem[start..].split_once(" - ")
}

pub fn without_copy_number(filename: &str) -> Cow<'_, str> {
    static COPY_NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r" \(\d+\)(\.[^.]+)$").unwrap());
    COPY_NUMBER.replace(filename, "$1")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn a_name_needs_an_artist_and_can_tell_the_album() {
        let artists = names(&["Juno"]);
        let stem = file_stem_with_album(&artists, "Paper Moon", "Best of").unwrap();
        assert_eq!(stem, "Juno - Paper Moon (from Best of)");
        assert_eq!(file_stem(&[], "Paper Moon"), None);
    }
}
