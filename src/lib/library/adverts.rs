use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::{Regex, escape};

use super::fields::{Field, Fields};
use super::tags;
use crate::domain::text::tidy;
use crate::domain::words::{Advert, Handling, Role, Word, Words, any_of, pattern, whole_word};

/// Words that only lead to an address, and the times in front of lyrics.
const LEADING: &str = r"(?:\[[\d:.]+\]|\b(?:downloaded|download|from|by|visit|at|on|for|free|more|music|exclusive|via|source)\b|[^\w\[\](){}]|_)*";

/// What follows the name of a website.
const PAGE: &str = r"(?:/[^\s\[\](){}]*)?";

/// Fields that are made to hold an address.
const LINKS: [&str; 9] = [
    "WOAR", "WOAF", "WOAS", "WORS", "WCOM", "WPUB", "WCOP", "WPAY", "PURL",
];

/// How sure it is that something is an advert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certainty {
    Certain,
    Possible,
}

#[derive(Debug, Clone)]
pub struct Adverts {
    certain: Finder,
    possible: Finder,
    /// Where songs and their tools come from. A link there tells something about the song.
    sources: Vec<String>,
}

impl Default for Adverts {
    fn default() -> Self {
        Self::new(&Words::default())
    }
}

impl Adverts {
    pub fn new(words: &Words) -> Self {
        let adverts = words.in_use(Role::Advert);
        let certain = adverts
            .iter()
            .filter(|word| word.handling == Handling::Automatic);
        let sources = words.in_use(Role::Source).into_iter();
        Self {
            certain: Finder::new(certain),
            possible: Finder::new(&adverts),
            sources: sources.map(|word| word.text.to_lowercase()).collect(),
        }
    }

    fn finder(&self, certainty: Certainty) -> &Finder {
        match certainty {
            Certainty::Certain => &self.certain,
            Certainty::Possible => &self.possible,
        }
    }

    /// Fields that could hold an advert, and the text to ask about.
    pub fn doubtful_fields(&self, fields: &Fields) -> BTreeMap<String, Vec<String>> {
        others(fields)
            .map(|(field, value)| (field.name().to_owned(), self.doubtful_in(value)))
            .filter(|(_, doubtful)| !doubtful.is_empty())
            .collect()
    }

    /// Doubtful fields wait for the answer.
    pub fn fields_with_adverts(&self, fields: &Fields) -> Vec<String> {
        others(fields)
            .filter(|(_, value)| {
                self.cut_from(value, Certainty::Certain).is_some()
                    && self.doubtful_in(value).is_empty()
            })
            .map(|(field, _)| field.name().to_owned())
            .collect()
    }

    /// What is left of the fields of a song that hold an advert.
    pub fn cleaned_fields(&self, song: &Path, certainty: Certainty) -> Fields {
        let fields = tags::read_fields(song).unwrap_or_default();
        others(&fields)
            .filter_map(|(field, value)| Some((field.clone(), self.cut_from(value, certainty)?)))
            .collect()
    }

    fn doubtful_in(&self, value: &str) -> Vec<String> {
        let certain = self.cut_from(value, Certainty::Certain);
        let value = certain.as_deref().unwrap_or(value);
        let Some(rest) = self.cut_from(value, Certainty::Possible) else {
            return Vec::new();
        };
        let mut cut = self.possible.names_in(value);
        for kept in self.possible.names_in(&rest) {
            if let Some(position) = cut.iter().position(|name| *name == kept) {
                cut.remove(position);
            }
        }
        cut
    }

    /// `None` when there is nothing to remove. Lyrics and descriptions can mention an address, so they only lose whole
    /// lines from the start and the end.
    fn cut_from(&self, value: &str, certainty: Certainty) -> Option<String> {
        if value.starts_with("<?xml") {
            return None;
        }
        let rest_of = |line| {
            self.cut_from_line(line, certainty)
                .filter(|_| !self.names_source(line))
        };
        let is_advert = |line| rest_of(line).is_some_and(|rest| rest.is_empty());
        let mut text = value.trim();
        while let Some((_, rest)) = text.split_once('\n').filter(|(line, _)| is_advert(line)) {
            text = rest.trim_start();
        }
        while let Some((rest, _)) = text.rsplit_once('\n').filter(|(_, line)| is_advert(line)) {
            text = rest.trim_end();
        }
        if !text.contains('\n')
            && let Some(rest) = rest_of(text)
        {
            return Some(rest);
        }
        (text != value.trim()).then(|| text.to_owned())
    }

    fn names_source(&self, line: &str) -> bool {
        let line = line.to_lowercase();
        self.sources.iter().any(|source| line.contains(source))
    }

    /// `None` when the line advertises nothing.
    pub fn cut_from_line(&self, line: &str, certainty: Certainty) -> Option<String> {
        self.finder(certainty).cut_from(line)
    }

    pub fn doubtful_in_line(&self, line: &str) -> Vec<String> {
        self.possible.names_in(line)
    }
}

#[derive(Debug, Clone)]
struct Finder {
    anywhere: Regex,
    in_brackets: Regex,
}

impl Finder {
    fn new<'w>(words: impl IntoIterator<Item = &'w Word>) -> Self {
        let mut starts = Vec::new();
        let mut endings = Vec::new();
        let mut others = Vec::new();
        for word in words {
            let text = word.text.as_str();
            match word.advert() {
                Advert::LinkStart => starts.push(format!(r"\b(?i:{})", escape(text))),
                Advert::WebsiteEnding => endings.push(format!("(?i:{})", escape(&text[1..]))),
                Advert::Website => others.push(format!(
                    r"(?:\bhttps?://)?\b(?:[\w-]+\.)*(?i:{})\b{PAGE}",
                    escape(text)
                )),
                Advert::Phrase => others.push(match word.without_bracket() {
                    Some(inside) => {
                        let inside = inside.trim_end_matches([')', ']', '}', ' ']);
                        format!(r"[\[({{]\s*{}\s*[\])}}]", pattern(inside))
                    }
                    None => whole_word(text),
                }),
            }
        }
        let anywhere = format!(
            r"(?:{})[^\s\[\](){{}}]+|(?:\b[\w.+-]+@)?\b(?:[\w-]+\.)+(?:{})\b{PAGE}|{}",
            any_of(starts),
            any_of(endings),
            any_of(others)
        );
        Self {
            in_brackets: compiled(&format!(
                r"(?i)\s*[\[({{]{LEADING}(?:{anywhere}){LEADING}[\])}}]"
            )),
            anywhere: compiled(&anywhere),
        }
    }

    fn cut_from(&self, line: &str) -> Option<String> {
        static ONLY_LEADING: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!("(?i)^{LEADING}$")).unwrap());
        if !self.anywhere.is_match(line) {
            return None;
        }
        let rest = self.in_brackets.replace_all(line, "");
        let rest = self.anywhere.replace_all(&rest, " ");
        Some(match ONLY_LEADING.is_match(&rest) {
            true => String::new(),
            false => tidy(rest.trim_matches([' ', '|', '-', '–', ',', ':'])),
        })
    }

    /// Phrases as they are, and only the website of an address.
    fn names_in(&self, text: &str) -> Vec<String> {
        let found = self.anywhere.find_iter(text);
        found
            .map(|found| {
                let name = found.as_str();
                match name.contains(char::is_whitespace) {
                    true => name.to_owned(),
                    false => website_of(name).to_owned(),
                }
            })
            .collect()
    }
}

/// The main fields are left out, because a song cannot do without them.
fn others(fields: &Fields) -> impl Iterator<Item = (&Field, &String)> {
    fields.iter().filter(|(field, _)| {
        let is_link = LINKS
            .iter()
            .any(|link| link.eq_ignore_ascii_case(field.name()));
        !is_link && !Field::MAIN.contains(field)
    })
}

fn website_of(address: &str) -> &str {
    let (_, address) = address.split_once("://").unwrap_or(("", address));
    let website = address.split(['/', '?', '#']).next().unwrap_or(address);
    let short = website.strip_prefix("www.");
    short.filter(|short| short.contains('.')).unwrap_or(website)
}

fn compiled(pattern: &str) -> Regex {
    Regex::new(pattern).expect("words are escaped")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_advert_goes() {
        let clean = |line| {
            Adverts::default()
                .cut_from_line(line, Certainty::Possible)
                .unwrap_or_else(|| line.to_owned())
        };
        assert_eq!(
            clean("Salute (feat. Murs) [www.example.is]"),
            "Salute (feat. Murs)"
        );
        assert_eq!(clean("Downloaded from vk.com/uploads"), "");
        assert_eq!(
            clean("2014 Strange Music | www.MzHipHop.com"),
            "2014 Strange Music"
        );
        assert_eq!(clean("Will.I.Am"), "Will.I.Am");
        assert_eq!(clean("6_idkill.Vega.Cih"), "6_idkill.Vega.Cih");
    }

    #[test]
    fn only_websites_the_user_named_go_without_asking() {
        let mut words = Words::default();
        words.add(Role::Advert, "songs.com").unwrap();
        words.add(Role::Source, "new.org").unwrap();
        let adverts = Adverts::new(&words);
        let judged = |text: &str| {
            let fields = Fields::from([(Field::COMMENT, text.to_owned())]);
            let doubtful = adverts.doubtful_fields(&fields).into_values().next();
            let is_certain = !adverts.fields_with_adverts(&fields).is_empty();
            (is_certain, doubtful.unwrap_or_default().join(" "))
        };
        assert_eq!(judged("https://www.Songs.com/a?b"), (true, "".into()));
        assert_eq!(judged("https://new.org/song"), (false, "".into()));
        assert_eq!(judged("https://a.new/song"), (false, "a.new".into()));
        assert_eq!(judged("by mysongs.com"), (false, "mysongs.com".into()));
        assert_eq!(
            judged("songs.com\nhttp://a.new/b\nThe first line\nIt is on a.com\nThe last line"),
            (false, "a.new".into())
        );
    }

    #[test]
    fn lyrics_that_mention_an_address_stay() {
        let cut = |text| Adverts::default().cut_from(text, Certainty::Possible);
        let lyrics = "[00:01.00]hiphopa.net\nGo to strange.com\nLast line";
        let kept = cut(lyrics).unwrap();
        assert_eq!(kept, "Go to strange.com\nLast line");
        assert_eq!(cut(&format!("First\n{kept}")), None);
    }

    #[test]
    fn links_to_the_song_itself_stay() {
        let cut = |text| Adverts::default().cut_from(text, Certainty::Possible);
        assert_eq!(cut("https://soundcloud.com/someone/song"), None);
        assert_eq!(cut("Visit http://someone.bandcamp.com"), None);
        let both = "www.Example.com\nhttps://soundcloud.com/someone/song";
        assert_eq!(cut(both).unwrap(), "https://soundcloud.com/someone/song");
    }
}
