use std::cmp::Reverse;

use regex::escape;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::text::tidy;

/// Matches nothing, for a list that has no words left.
const NEVER: &str = r"[^\s\S]";
const SHORTEST_ADVERT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Stands in front of a guest, as in "Song (feat. B)".
    Guest,
    /// Stands between artists, as in "A & B".
    Between,
    /// Is cut out wherever it stands.
    Advert,
    /// A website whose links tell where a song comes from.
    Source,
    /// Tells that a guest may be no guest, as in "(feat. B Remix)".
    NoName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Handling {
    Off,
    Ask,
    Automatic,
}

/// The ways to describe an advert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advert {
    /// Such as "https://".
    LinkStart,
    /// Such as ".com".
    WebsiteEnding,
    /// Such as "example.com".
    Website,
    /// Such as "(Free Download)".
    Phrase,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub role: Role,
    pub text: String,
    pub handling: Handling,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WordError {
    #[error("Write a word or a sign first")]
    Empty,
    #[error("“{0}” is already in the list")]
    Known(String),
    #[error("“{0}” is too short, it would cut pieces out of good titles")]
    TooShort(String),
}

const KNOWN: [(Role, Handling, &[&str]); 8] = [
    (
        Role::Guest,
        Handling::Automatic,
        &["feat.", "ft.", "featuring", "w/"],
    ),
    (Role::Guest, Handling::Ask, &["(with", "(+"]),
    (
        Role::Between,
        Handling::Ask,
        &["&", ",", "/", "x", "×", "and", "with", "vs.", "+", "|"],
    ),
    (Role::Between, Handling::Off, &["X"]),
    (
        Role::Advert,
        Handling::Ask,
        &[
            "https://", "http://", "www.", ".com", ".net", ".org", ".ir", ".ru", ".info",
        ],
    ),
    (
        Role::Advert,
        Handling::Off,
        &[
            "(Official Video)",
            "(Official Music Video)",
            "(Official Audio)",
            "(Lyric Video)",
            "(Visualizer)",
            "(Free Download)",
        ],
    ),
    (
        Role::Source,
        Handling::Automatic,
        &[
            "soundcloud.com",
            "bandcamp.com",
            "youtube.com",
            "youtu.be",
            "spotify.com",
            "music.apple.com",
            "deezer.com",
            "tidal.com",
            "audiomack.com",
            "suno.com",
            "archive.org",
            "musicbrainz.org",
            "lame.sf.net",
        ],
    ),
    (
        Role::NoName,
        Handling::Automatic,
        &[
            "prod", "produced", "remix", "edit", "version", "mix", "slowed", "reverb", "sped",
        ],
    ),
];

impl Role {
    pub fn handlings(self) -> &'static [Handling] {
        match self {
            Self::Guest | Self::Between | Self::Advert => {
                &[Handling::Off, Handling::Ask, Handling::Automatic]
            }
            Self::Source | Self::NoName => &[Handling::Off, Handling::Automatic],
        }
    }
}

impl Word {
    /// What could mean anything is asked about, while a certain website or phrase was named on purpose.
    fn new(role: Role, text: String) -> Self {
        let mut word = Self {
            role,
            text,
            handling: Handling::Automatic,
        };
        let is_vague = match role {
            Role::Guest | Role::Between => true,
            Role::Advert => matches!(word.advert(), Advert::LinkStart | Advert::WebsiteEnding),
            Role::Source | Role::NoName => false,
        };
        if is_vague {
            word.handling = Handling::Ask;
        }
        word
    }

    pub fn advert(&self) -> Advert {
        match self.text.as_str() {
            text if text.ends_with('/') || text == "www." => Advert::LinkStart,
            text if text.contains(char::is_whitespace) || self.without_bracket().is_some() => {
                Advert::Phrase
            }
            text if text.starts_with('.') => Advert::WebsiteEnding,
            text if text.trim_end_matches('.').contains('.') => Advert::Website,
            _ => Advert::Phrase,
        }
    }

    fn is(&self, role: Role, text: &str) -> bool {
        self.role == role && self.text == text
    }

    pub fn is_built_in(&self) -> bool {
        known().any(|known| known.is(self.role, &self.text))
    }

    /// "(with" only counts inside brackets, of any kind.
    pub fn without_bracket(&self) -> Option<&str> {
        self.text.strip_prefix(['(', '[', '{']).map(str::trim)
    }

    fn key(&self) -> (bool, String) {
        let bare = self.without_bracket().unwrap_or(&self.text);
        let is_open = bare == self.text;
        match bare.trim_end_matches('.') {
            "" => (is_open, bare.to_owned()),
            letter if letter.chars().count() == 1 => (is_open, letter.to_owned()),
            word => (is_open, word.to_lowercase()),
        }
    }

    pub fn pattern(&self) -> String {
        pattern(self.without_bracket().unwrap_or(&self.text))
    }
}

/// A last dot can be left out. Only a single letter has to be written the same way, because "Lil Nas X" is a name.
pub fn pattern(text: &str) -> String {
    let bare = match text.trim_end_matches('.') {
        "" => text,
        bare => bare,
    };
    let case = if bare.chars().count() == 1 { "-i" } else { "i" };
    let end = match bare.ends_with(char::is_alphanumeric) {
        true => r"\b\.?",
        false => "",
    };
    let parts: Vec<String> = bare.split_whitespace().map(escape).collect();
    format!("(?{case}:{}){end}", parts.join(r"\s+"))
}

/// Keeps "mix" from being found in "remix".
pub fn whole_word(text: &str) -> String {
    let start = match text.starts_with(char::is_alphanumeric) {
        true => r"\b",
        false => "",
    };
    format!("{start}{}", pattern(text))
}

pub fn any_of(patterns: Vec<String>) -> String {
    match patterns.is_empty() {
        true => NEVER.to_owned(),
        false => patterns.join("|"),
    }
}

fn known() -> impl Iterator<Item = Word> {
    KNOWN.into_iter().flat_map(|(role, handling, texts)| {
        texts.iter().map(move |&text| Word {
            role,
            text: text.to_owned(),
            handling,
        })
    })
}

/// Only what the user changed about the known words, so that words Adrenaline learns later still arrive.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Words {
    changed: Vec<Word>,
}

impl Words {
    pub fn all(&self, role: Role) -> impl Iterator<Item = Word> {
        let own = self.changed.iter().filter(|word| !word.is_built_in());
        let known = known().map(|word| {
            let mut changed = self.changed.iter();
            let changed = changed.find(|changed| changed.is(word.role, &word.text));
            changed.cloned().unwrap_or(word)
        });
        known
            .chain(own.cloned())
            .filter(move |word| word.role == role)
    }

    /// The longest first, so that "w//" is not taken for "w/".
    pub fn in_use(&self, role: Role) -> Vec<Word> {
        let words = self.all(role);
        let mut words: Vec<Word> = words
            .filter(|word| word.handling != Handling::Off)
            .collect();
        words.sort_by_key(|word| Reverse(word.text.len()));
        words
    }

    pub fn is_changed(&self, role: Role) -> bool {
        self.changed.iter().any(|word| word.role == role)
    }

    /// Examples such as "(with// ...)" are understood too.
    pub fn add(&mut self, role: Role, text: &str) -> Result<Word, WordError> {
        let mut text = tidy(text);
        if role == Role::Guest {
            let ends = [' ', ')', ']', '}', '…'];
            text = text
                .trim_end_matches(ends)
                .trim_end_matches("...")
                .trim_end()
                .to_owned();
        }
        let word = Word::new(role, text);
        if word.without_bracket().unwrap_or(&word.text).is_empty() {
            return Err(WordError::Empty);
        }
        if role == Role::Advert && word.text.chars().count() < SHORTEST_ADVERT {
            return Err(WordError::TooShort(word.text));
        }
        if self.all(role).any(|known| known.key() == word.key()) {
            return Err(WordError::Known(word.text));
        }
        self.changed.push(word.clone());
        Ok(word)
    }

    pub fn handle(&mut self, word: Word) {
        self.forget(&word);
        if !known().any(|known| known == word) {
            self.changed.push(word);
        }
    }

    pub fn forget(&mut self, word: &Word) {
        self.changed
            .retain(|changed| !changed.is(word.role, &word.text));
    }

    pub fn forget_changes(&mut self, role: Role) {
        self.changed.retain(|word| word.role != role);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_add_to_the_known_words() {
        let mut words = Words::default();
        let added = words.add(Role::Guest, " (with// ...) ").unwrap();
        assert_eq!(added.text, "(with//");
        assert_eq!(
            words.add(Role::Guest, "FEAT"),
            Err(WordError::Known("FEAT".into()))
        );
        assert_eq!(words.add(Role::Guest, "( )"), Err(WordError::Empty));

        let mut feat = words.all(Role::Guest).next().unwrap();
        feat.handling = Handling::Off;
        words.handle(feat.clone());
        assert!(
            !words
                .in_use(Role::Guest)
                .iter()
                .any(|word| word.text == "feat.")
        );
        assert_eq!(words.all(Role::Guest).last().unwrap(), added);

        feat.handling = Handling::Automatic;
        words.handle(feat);
        words.forget(&added);
        assert_eq!(words, Words::default());
    }
}
