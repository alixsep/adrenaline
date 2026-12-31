use std::sync::LazyLock;

use regex::Regex;

use crate::library::fields::Field;

const NAMES: [Field; 5] = [
    Field::TITLE,
    Field::ARTIST,
    Field::ALBUM,
    Field::ALBUM_ARTIST,
    Field::GENRE,
];

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)https?://\S+|\bwww\.\S+|\bt\.me/\S+|@\w{4,}|\b[\w-]+(\.[\w-]+)*\.(com|net|org|ir|ru|info|biz|cc|xyz|top|site|club|online)\b(/\S*)?",
    )
    .unwrap()
});
static BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*(\([^()]*\)|\[[^\[\]]*\]|\{[^{}]*\})").unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w'’]+").unwrap());

/// The value without website addresses, or nothing when there are none in it.
pub fn without_ads(field: &Field, value: &str) -> Option<String> {
    if field.is_data() || !ADDRESS.is_match(value) {
        return None;
    }
    if field.is_long() && value.contains('\n') {
        let lines = value.lines().filter(|line| !ADDRESS.is_match(line));
        return Some(lines.collect::<Vec<_>>().join("\n").trim().to_owned());
    }
    if !NAMES.contains(field) {
        return Some(String::new());
    }
    let without_brackets = BRACKETS.replace_all(value, |found: &regex::Captures| {
        match ADDRESS.is_match(&found[0]) {
            true => String::new(),
            false => found[0].to_owned(),
        }
    });
    let clean = ADDRESS.replace_all(&without_brackets, "");
    Some(
        clean
            .trim_matches([' ', '-', '|', '_', '~', '•'])
            .to_owned(),
    )
}

/// Words written in capitals keep them unless the whole text is.
pub fn capitalised(text: &str) -> String {
    let is_shouted = !text.chars().any(char::is_lowercase);
    WORD.replace_all(text, |word: &regex::Captures| {
        let mut letters = word[0].chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        let rest = match is_shouted {
            true => letters.as_str().to_lowercase(),
            false => letters.as_str().to_owned(),
        };
        first.chain(rest.chars()).collect::<String>()
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ads_go_and_music_stays() {
        let clean = |field: Field, value: &str| without_ads(&field, value);
        assert_eq!(
            clean(Field::TITLE, "Song [Example.Com]").as_deref(),
            Some("Song")
        );
        assert_eq!(
            clean(Field::TITLE, "Song (Live) - site.ir").as_deref(),
            Some("Song (Live)")
        );
        assert_eq!(
            clean(Field::COMMENT, "Get more at vk.com/x").as_deref(),
            Some("")
        );
        let lyrics = "First line\nt.me/channel\nLast line";
        assert_eq!(
            clean(Field::LYRICS, lyrics).as_deref(),
            Some("First line\nLast line")
        );
        for music in ["P.I.M.P.", "Mr. Blue", "will.i.am", "Vol.2", "@ 3AM"] {
            assert_eq!(clean(Field::TITLE, music), None);
        }
    }

    #[test]
    fn capitals_are_kept_unless_everything_is_shouted() {
        assert_eq!(capitalised("dog days with USA"), "Dog Days With USA");
        assert_eq!(capitalised("DON'T STOP"), "Don't Stop");
    }
}
