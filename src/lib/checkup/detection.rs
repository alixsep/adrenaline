use std::collections::HashSet;
use std::ops::Range;

use regex::Regex;

use crate::domain::words::{Handling, Role, Word, Words, any_of, whole_word};
use crate::library::adverts::Adverts;

/// Signs that separate names without spaces around them.
const TIGHT: [char; 4] = [',', '&', '/', ';'];

/// Everything that is recognised in names and titles, made from the words of the user.
#[derive(Debug, Clone)]
pub struct Detection {
    pub adverts: Adverts,
    /// Separates names for sure.
    certain: Regex,
    /// Could separate names, or belong to one.
    possible: Regex,
    pub(super) in_brackets: Regex,
    pub(super) without_brackets: Regex,
    certain_guest: Regex,
    no_name: Regex,
}

impl Default for Detection {
    fn default() -> Self {
        Self::new(&Words::default())
    }
}

impl Detection {
    pub fn new(words: &Words) -> Self {
        let guests = words.in_use(Role::Guest);
        let between = words.in_use(Role::Between);
        let is_certain = |word: &&Word| word.handling == Handling::Automatic;
        let is_open = |word: &&Word| word.without_bracket().is_none();
        let no_names = words.in_use(Role::NoName).into_iter();
        Self {
            adverts: Adverts::new(words),
            certain: separator(
                between.iter().filter(is_certain),
                guests.iter().filter(is_open).filter(is_certain),
            ),
            possible: separator(between.iter(), guests.iter().filter(is_open)),
            in_brackets: compiled(&format!(
                r"\s*[\[({{]\s*(?<key>{})(?<names>(?:[^\[\](){{}}]|\([^()]*\))+)(?<end>[\])}}]|$)",
                any_of(guests.iter().map(Word::pattern).collect())
            )),
            without_brackets: compiled(&format!(
                r"(?<before>\S)\s+(?<key>{})(?<names>[^\[\](){{}}]+)",
                any_of(guests.iter().filter(is_open).map(Word::pattern).collect())
            )),
            certain_guest: compiled(&format!(
                "^(?:{})$",
                any_of(
                    guests
                        .iter()
                        .filter(is_certain)
                        .map(Word::pattern)
                        .collect()
                )
            )),
            no_name: compiled(&any_of(
                no_names.map(|word| whole_word(&word.text)).collect(),
            )),
        }
    }

    pub fn split_artists(&self, artists: &[String], kept_whole: &HashSet<String>) -> Vec<String> {
        let pieces = artists
            .iter()
            .flat_map(|artist| split(artist, &self.possible, &self.kept_in(artist, kept_whole)));
        distinct(pieces.map(str::to_owned))
    }

    /// Only what surely separates artists, because "A & B" can be the name of one.
    pub fn split_certain(&self, artists: &[String], kept_whole: &HashSet<String>) -> Vec<String> {
        let pieces = artists
            .iter()
            .flat_map(|artist| split(artist, &self.certain, &self.kept_in(artist, kept_whole)))
            .flat_map(|name| {
                let mut names = self.split_artists(&[name.to_owned()], kept_whole);
                if names.len() > 1 {
                    names = vec![name.to_owned()];
                }
                names
            });
        distinct(pieces)
    }

    /// Splits this name and leaves the others alone.
    pub fn split_one(
        &self,
        artists: &[String],
        name: &str,
        kept_whole: &HashSet<String>,
    ) -> Vec<String> {
        let others = artists.iter().filter(|artist| *artist != name).cloned();
        self.split_artists(artists, &others.chain(kept_whole.iter().cloned()).collect())
    }

    pub fn could_be_several(&self, name: &str, kept_whole: &HashSet<String>) -> bool {
        self.possible.is_match(name) && self.split_artists(&[name.to_owned()], kept_whole).len() > 1
    }

    pub fn is_certain_guest(&self, key: &str) -> bool {
        self.certain_guest.is_match(key)
    }

    pub fn is_no_name(&self, text: &str) -> bool {
        self.no_name.is_match(text)
    }

    /// Where names that stay in one piece stand between separators, the longest first.
    fn kept_in(&self, text: &str, kept_whole: &HashSet<String>) -> Vec<Range<usize>> {
        let separators: Vec<Range<usize>> = self
            .possible
            .find_iter(text)
            .map(|found| found.range())
            .collect();
        if separators.is_empty() {
            return Vec::new();
        }
        let lowercase = text.to_lowercase();
        let mut kept: Vec<Range<usize>> = kept_whole
            .iter()
            .filter_map(|name| {
                let start = lowercase.find(&name.to_lowercase())?;
                let range = start..start + name.len();
                let is_alone = (start == 0 || separators.iter().any(|found| found.end == start))
                    && (range.end == text.len()
                        || separators.iter().any(|found| found.start == range.end));
                (is_alone && text.get(range.clone()).is_some()).then_some(range)
            })
            .collect();
        kept.sort_by_key(|range| std::cmp::Reverse(range.len()));
        let mut apart: Vec<Range<usize>> = Vec::new();
        for range in kept {
            if !apart.iter().any(|other| overlap(other, &range)) {
                apart.push(range);
            }
        }
        apart
    }
}

fn overlap(one: &Range<usize>, other: &Range<usize>) -> bool {
    one.start < other.end && other.start < one.end
}

fn split<'t>(text: &'t str, separator: &Regex, kept: &[Range<usize>]) -> Vec<&'t str> {
    let mut names = Vec::new();
    let mut start = 0;
    for found in separator.find_iter(text) {
        if !kept.iter().any(|range| overlap(range, &found.range())) {
            names.push(&text[start..found.start()]);
            start = found.end();
        }
    }
    names.push(&text[start..]);
    names
}

fn distinct(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && seen.insert(name.to_lowercase()))
        .collect()
}

/// Takes the comma and the word of "A, B, and C" together.
fn separator<'a>(
    between: impl Iterator<Item = &'a Word>,
    guests: impl Iterator<Item = &'a Word>,
) -> Regex {
    let (tight, spaced): (Vec<&Word>, Vec<&Word>) =
        between.partition(|word| word.text.chars().all(|sign| TIGHT.contains(&sign)));
    let patterns = |words: Vec<&Word>| words.into_iter().map(Word::pattern).collect();
    let mut tight: Vec<String> = patterns(tight);
    tight.push(";".into());
    let (tight, spaced) = (any_of(tight), any_of(patterns(spaced)));
    let guests = any_of(guests.map(before_name).collect());
    compiled(&format!(
        r"(?:\s*(?:{tight}))+\s*(?:(?:{spaced})\s+)?|\s+(?:{spaced})\s+|\s+(?:{guests})"
    ))
}

fn before_name(word: &Word) -> String {
    let gap = match word
        .text
        .trim_end_matches('.')
        .ends_with(char::is_alphanumeric)
    {
        true => r"(?:\s+|\.\s*)",
        false => r"\s*",
    };
    format!("{}{gap}", word.pattern())
}

fn compiled(pattern: &str) -> Regex {
    Regex::new(pattern).expect("words are escaped")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn only_featured_artists_are_separated_without_asking() {
        let detection = Detection::default();
        let kept = HashSet::from(["Timi x ypz".to_owned()]);
        let artists = names(&["Timi x ypz feat. Nas & MURS", "nas & murs", "Lex, "]);
        let split = detection.split_certain(&artists, &kept);
        assert_eq!(split, names(&["Timi x ypz", "Nas & MURS", "Lex"]));
        assert!(!detection.could_be_several("Timi x ypz", &kept));
        assert!(detection.could_be_several("Nas & MURS", &kept));
        let one = detection.split_one(&names(&["A & B", "C & D"]), "C & D", &kept);
        assert_eq!(one, names(&["A & B", "C", "D"]));
        let listed = detection.split_artists(&names(&["A, B, and C w/ D"]), &kept);
        assert_eq!(listed, names(&["A", "B", "C", "D"]));
    }

    #[test]
    fn artists_split_on_separators_unless_kept_whole() {
        let detection = Detection::default();
        let kept = HashSet::from(["Tyler, The Creator".to_owned()]);
        let artists = names(&[
            "22Gz feat. Jackboy, 22gz",
            "Tyler, The Creator",
            "Max x Lex",
            "Lil Nas X Feat. Cardi B",
            "Nas & tyler, the creator, MURS",
        ]);
        let split = [
            "22Gz",
            "Jackboy",
            "Tyler, The Creator",
            "Max",
            "Lex",
            "Lil Nas X",
            "Cardi B",
            "Nas",
            "MURS",
        ];
        assert_eq!(detection.split_artists(&artists, &kept), names(&split));
    }
}
