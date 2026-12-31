use std::collections::HashSet;
use std::slice::from_ref;
use std::sync::LazyLock;

use regex::Regex;

use super::detection::Detection;
use super::disagreements::KnownSpellings;
use super::naming::artist_and_title;
use crate::domain::text::{name_key, tidy};
use crate::domain::track::Tags;

const TITLE_ENDS: [char; 5] = [' ', '-', '–', ',', '/'];

/// A song whose title or album named other artists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credited {
    pub title: String,
    pub album: String,
    pub artists: Vec<String>,
    /// Whether nobody has to look at it before it is changed.
    pub is_certain: bool,
}

struct Credit {
    title: String,
    names: String,
    is_certain: bool,
    /// Old tags cut long titles short, and with them the last name.
    is_cut_off: bool,
}

pub struct Names<'a> {
    pub detection: &'a Detection,
    pub kept_whole: &'a HashSet<String>,
    pub known: &'a KnownSpellings<'a>,
}

pub fn credited(tags: &Tags, names: &Names) -> Option<Credited> {
    // A guest would become the main artist.
    if tags.artists.is_empty() {
        return None;
    }
    let mut song = Credited {
        title: tags.title.clone(),
        album: without_guests(&tags.album, names),
        artists: tags.artists.clone(),
        is_certain: true,
    };
    while let Some(credit) = next_credit(&song.title, names.detection)
        .or_else(|| artist_before_title(&song.title, tags, names))
    {
        let (mut guests, is_certain) = names.split(&credit.names);
        if credit.is_cut_off {
            guests = names.detection.split_artists(&guests, names.kept_whole);
        }
        song.is_certain &= is_certain && credit.is_certain;
        song.title = tidy(credit.title.trim_end_matches(TITLE_ENDS));
        for guest in guests {
            let guest = names.known.respell_guest(&guest);
            let is_there = |name: &String| {
                is_same(name, &guest) || (credit.is_cut_off && name.starts_with(&guest))
            };
            if !song.artists.iter().any(is_there) {
                song.artists.push(guest);
            }
        }
    }
    if tags.album == tags.title {
        song.album.clone_from(&song.title);
    }
    let is_new = song.title != tags.title || song.album != tags.album;
    (is_new && has_words(&song.title)).then_some(song)
}

/// Artists that would be forgotten if the file was renamed after its tags.
pub fn only_in_filename(stem: &str, tags: &Tags, names: &Names) -> Vec<String> {
    let Some((artists, title)) = artist_and_title(stem) else {
        return Vec::new();
    };
    let named = Tags {
        title: title.to_owned(),
        artists: names.split(artists).0,
        ..Tags::default()
    };
    let mut named = credited(&named, names).map_or(named.artists, |song| song.artists);
    if let Some((between, _)) = title.rsplit_once(" - ") {
        named.extend(between.split(" - ").map(str::to_owned));
    }
    // A name cannot hold every character, so "k?d" is "k_d" there.
    let key = |name: &str| name_key(name).replace('_', "");
    let members = names
        .detection
        .split_artists(&tags.artists, &HashSet::new());
    let known: Vec<String> = tags
        .artists
        .iter()
        .chain(&members)
        .chain([&tags.title, &tags.album])
        .map(|name| key(name))
        .collect();
    let is_known = |name: &String| {
        let name = key(name);
        let is_part = |known: &String| name.chars().count() > 3 && known.contains(&name);
        !name.contains(char::is_alphabetic)
            || known.iter().any(|known| *known == name || is_part(known))
    };
    let forgotten_in = |name: String| {
        let mut members = names
            .detection
            .split_artists(from_ref(&name), names.kept_whole);
        let count = members.len();
        members.retain(|name| !is_known(name));
        match is_known(&name) || members.len() < count {
            true => members,
            false => vec![name],
        }
    };
    named
        .into_iter()
        .flat_map(forgotten_in)
        .map(|name| names.known.respell_guest(&name))
        .collect()
}

/// Singles repeat the title as the name of the album.
fn without_guests(album: &str, names: &Names) -> String {
    let rest = next_credit(album, names.detection)
        .filter(|credit| credit.is_certain && names.split(&credit.names).1)
        .map(|credit| tidy(credit.title.trim_end_matches(TITLE_ENDS)));
    match rest.filter(|rest| has_words(rest)) {
        Some(rest) => rest,
        None => album.to_owned(),
    }
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn next_credit(title: &str, detection: &Detection) -> Option<Credit> {
    /// Such as "JL (Of B. Hood)".
    static ASIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^()]*\)").unwrap());
    let (found, is_open) = match detection.in_brackets.captures(title) {
        Some(found) => (found, false),
        None => (detection.without_brackets.captures(title)?, true),
    };
    let whole = found.get(0)?;
    let before = found.name("before").map_or("", |before| before.as_str());
    let names = &found["names"];
    let (names, title_goes_on) = match names.split_once(" - ").filter(|_| is_open) {
        Some((names, rest)) => (names, format!(" - {rest}")),
        None => (names, String::new()),
    };
    let is_other_word = ["o ", "out ", " of "]
        .iter()
        .any(|word| names.to_lowercase().starts_with(word));
    let names = names
        .trim_start_matches([' ', '.', ':', ','])
        .trim_end_matches([' ', ':', ',']);
    let has_aside = ASIDE.is_match(names);
    if names.is_empty() || is_other_word || (has_aside && detection.is_no_name(names)) {
        return None;
    }
    let key = &found["key"];
    let could_be_feet =
        key.to_lowercase().starts_with("ft") && before.ends_with(|c: char| c.is_ascii_digit());
    let is_cut_off = found.name("end").is_some_and(|end| end.is_empty());
    let after = &title[whole.end()..];
    let gap = if after.starts_with([')', ']', '}']) {
        ""
    } else {
        " "
    };
    Some(Credit {
        title: format!(
            "{}{before}{title_goes_on}{gap}{after}",
            &title[..whole.start()]
        ),
        names: ASIDE.replace_all(names, "").into_owned(),
        is_certain: detection.is_certain_guest(key)
            && !could_be_feet
            && title_goes_on.is_empty()
            && !is_cut_off
            && !has_aside,
        is_cut_off,
    })
}

/// Titles like "Artist - Title", as downloads often have them.
fn artist_before_title(title: &str, tags: &Tags, names: &Names) -> Option<Credit> {
    let (artists, title) = title.split_once(" - ")?;
    let (split, _) = names.split(artists);
    let is_theirs = split
        .iter()
        .any(|name| tags.artists.iter().any(|artist| is_same(artist, name)));
    is_theirs.then(|| Credit {
        title: title.to_owned(),
        names: artists.to_owned(),
        is_certain: false,
        is_cut_off: false,
    })
}

impl Names<'_> {
    /// The names, and whether it is certain that they are names. "A & B" stays in one piece, since it can be one artist.
    fn split(&self, text: &str) -> (Vec<String>, bool) {
        let names = self
            .detection
            .split_certain(&[text.to_owned()], self.kept_whole);
        let names = names.iter().map(|name| tidy(name)).collect();
        (names, !self.detection.is_no_name(text))
    }
}

fn is_same(one: &str, other: &str) -> bool {
    let (key, other_key) = (name_key(one), name_key(other));
    match key.is_empty() || other_key.is_empty() {
        true => one == other,
        false => key == other_key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::Track;

    fn check(artists: &[&str], title: &str) -> Option<(String, String, bool)> {
        let song = |artists: &[&str], title: &str| Track {
            tags: Tags {
                title: title.into(),
                artists: artists.iter().map(|&name| name.into()).collect(),
                ..Tags::default()
            },
            ..Track::default()
        };
        let library = [song(&["Krizz Kaliko", "MURS", "Tyler, The Creator"], "")];
        let names = Names {
            detection: &Detection::default(),
            kept_whole: &HashSet::from(["Tyler, The Creator".to_owned()]),
            known: &KnownSpellings::of(&library),
        };
        let found = credited(&song(artists, title).tags, &names)?;
        Some((found.title, found.artists.join("; "), found.is_certain))
    }

    #[test]
    fn guests_move_from_the_title_to_the_artists() {
        let cases = [
            (
                "Overtime (Feat. 816 Boyz) (Bonus Track)",
                "Overtime (Bonus Track)",
                "Nas; 816 Boyz",
            ),
            (
                "Paint [ft. Murs & krizz kaliko]",
                "Paint",
                "Nas; Murs & krizz kaliko",
            ),
            (
                "Big (feat. Tyler, The Creator & YG)",
                "Big",
                "Nas; Tyler, The Creator & YG",
            ),
            (
                "One Touch (feat. AlunaGeorge and Rae)",
                "One Touch",
                "Nas; AlunaGeorge and Rae",
            ),
            (
                "Box Chevy 6 feat. nas ft. Rittz",
                "Box Chevy 6",
                "Nas; Rittz",
            ),
            ("Tsunami w/ neku~", "Tsunami", "Nas; neku~"),
            ("Rain (feat. KRIZZKALIKO)", "Rain", "Nas; Krizz Kaliko"),
            ("Clique (ft. Kiddo A.I.)", "Clique", "Nas; Kiddo A.I."),
            ("Low (Don Remix feat. YG)", "Low (Don Remix)", "Nas; YG"),
        ];
        for (title, clean, artists) in cases {
            let expected = Some((clean.to_owned(), artists.to_owned(), true));
            assert_eq!(check(&["Nas"], title), expected, "{title}");
        }
    }

    #[test]
    fn doubtful_guests_are_left_to_the_user() {
        let cases = [
            "Dance No More (with Kaleena)",
            "Dance No More (with MURS)",
            "6 ft. Under",
            "Nas - Live",
            "Alexa (feat. Rece Miller, Tyrese Colli",
            "Song (feat. Someone Remix)",
            "Far Out (Feat. JL (Of B. Hood), Rittz)",
        ];
        for title in cases {
            assert_eq!(
                check(&["Nas"], title).map(|found| found.2),
                Some(false),
                "{title}"
            );
        }
        let twice = check(&["Yung Flex"], "Let It Rain (feat. YUNGFLEX)").unwrap();
        assert_eq!(twice.1, "Yung Flex");
        let cut_off = check(
            &["Nas", "Rece", "Tyrese Collins"],
            "A (feat. Rece, Tyrese Colli",
        );
        assert_eq!(cut_off.unwrap().1, "Nas; Rece; Tyrese Collins");
    }

    #[test]
    fn titles_that_only_look_like_collaborations_stay() {
        let titles = [
            "Dust + Stars",
            "CARNIVAL x FEIN (Slowed + Reverb)",
            "Peanut Butter & Tears",
            "Detroit vs. Everybody",
            "You Belong with Me",
            "Live w/o You",
            "A Feat of Strength",
            "Left",
            "(feat. YG)",
            "Song (feat. YG (Remix))",
            "Fisher - Losing It",
        ];
        for title in titles {
            assert_eq!(check(&["Nas"], title), None, "{title}");
        }
    }
}
