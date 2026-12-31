use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::Error;

use crate::library::artwork::embeddable;
use crate::library::fields::{Field, Fields, joined};
use crate::online::agent;

pub const SERVICE: &str = "musicbrainz.org";
/// MusicBrainz asks for no more than one request a second.
pub const PAUSE: Duration = Duration::from_millis(1100);

const COVERS: &str = "https://coverartarchive.org/release-group";
const BUSY: u16 = 503;
const MISSING: u16 = 404;
const ALBUMS_TRIED: usize = 3;
/// It is often busy or silent for a while, so a question is asked again until this has passed.
const PATIENCE: Duration = Duration::from_secs(40);
const LARGEST_DIFFERENCE: Duration = Duration::from_secs(4);
const MOST_MATCHES: usize = 8;
const VARIOUS_ARTISTS: &str = "Various Artists";

static IN_BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*[(\[][^)\]]*[)\]]").unwrap());

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub fields: Fields,
    album_id: String,
}

#[derive(Debug, Deserialize)]
struct Answer {
    recordings: Vec<Recording>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Recording {
    title: String,
    #[serde(default)]
    length: Option<u64>,
    #[serde(default)]
    artist_credit: Vec<Credit>,
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Debug, Deserialize)]
struct Credit {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Release {
    title: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    artist_credit: Vec<Credit>,
    release_group: ReleaseGroup,
    #[serde(default)]
    track_count: u32,
    #[serde(default)]
    media: Vec<Medium>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct ReleaseGroup {
    id: String,
    #[serde(default)]
    primary_type: Option<String>,
    #[serde(default)]
    secondary_types: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Medium {
    #[serde(default)]
    position: u32,
    #[serde(default)]
    track_count: u32,
    #[serde(default)]
    track_offset: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct AlbumAnswer {
    release_groups: Vec<Album>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Album {
    id: String,
    title: String,
    #[serde(default)]
    artist_credit: Vec<Credit>,
}

/// The albums this recording appeared on, most likely first.
pub fn find(question: &Question) -> Result<Vec<Match>, Error> {
    let answer: Answer = ask("recording", &query(question))?;
    Ok(matches(answer, question))
}

fn ask<T: DeserializeOwned>(kind: &str, query: &str) -> Result<T, Error> {
    let request = || {
        agent()
            .get(format!("https://{SERVICE}/ws/2/{kind}"))
            .query("query", query)
            .query("fmt", "json")
            .query("limit", "50")
            .call()
    };
    let started = Instant::now();
    let mut response = request();
    while started.elapsed() < PATIENCE
        && matches!(
            response,
            Err(Error::StatusCode(BUSY) | Error::Timeout(_) | Error::Io(_))
        )
    {
        std::thread::sleep(PAUSE);
        response = request();
    }
    response?.body_mut().read_json()
}

pub fn find_cover(found: &Match) -> Option<Vec<u8>> {
    cover_of(&found.album_id).ok()?
}

/// Only albums whose title and artist both agree are considered, since nobody checks the picture beforehand.
pub fn find_album_cover(artist: &str, album: &str) -> Result<Option<Vec<u8>>, Error> {
    let title = without_brackets(album);
    let query = format!(
        r#"releasegroup:"{}" AND artist:"{}""#,
        phrase(&title),
        phrase(artist)
    );
    std::thread::sleep(PAUSE);
    let answer: AlbumAnswer = ask("release-group", &query)?;
    let is_by_artist = |found: &&Album| {
        let mut credits = found.artist_credit.iter();
        credits.any(|credit| is_same(&credit.name, artist))
    };
    let mut albums: Vec<&Album> = answer.release_groups.iter().filter(is_by_artist).collect();
    albums.retain(|found| is_same(&without_brackets(&found.title), &title));
    albums.sort_by_key(|found| !is_same(&found.title, album));
    for found in albums.into_iter().take(ALBUMS_TRIED) {
        if let Some(cover) = cover_of(&found.id)? {
            return Ok(Some(cover));
        }
    }
    Ok(None)
}

fn cover_of(album_id: &str) -> Result<Option<Vec<u8>>, Error> {
    let address = format!("{COVERS}/{album_id}/front-1200");
    match agent().get(address).call() {
        Ok(mut response) => Ok(embeddable(response.body_mut().read_to_vec()?)),
        Err(Error::StatusCode(MISSING)) => Ok(None),
        Err(error) => Err(error),
    }
}

fn without_brackets(title: &str) -> String {
    match IN_BRACKETS.replace_all(title, "").trim() {
        "" => title.to_owned(),
        title => title.to_owned(),
    }
}

fn phrase(text: &str) -> String {
    text.replace(['"', '\\'], " ").trim().to_owned()
}

fn query(question: &Question) -> String {
    let artist = question.artist.split(';').next().unwrap_or_default();
    let shortest = question.duration.saturating_sub(LARGEST_DIFFERENCE);
    let longest = question.duration + LARGEST_DIFFERENCE;
    format!(
        r#"recording:"{}" AND artist:"{}" AND status:official AND dur:[{} TO {}]"#,
        phrase(&IN_BRACKETS.replace_all(&question.title, "")),
        phrase(artist),
        shortest.as_millis(),
        longest.as_millis(),
    )
}

fn matches(answer: Answer, question: &Question) -> Vec<Match> {
    let mut found: Vec<(&Recording, &Release)> = answer
        .recordings
        .iter()
        .flat_map(|recording| {
            recording
                .releases
                .iter()
                .map(move |album| (recording, album))
        })
        .collect();
    found.sort_by_cached_key(|(recording, album)| {
        let length = Duration::from_millis(recording.length.unwrap_or_default());
        (
            !is_same(&recording.title, &question.title),
            !is_same(&album.title, &question.album),
            names(&album.artist_credit) == VARIOUS_ARTISTS,
            !album.release_group.secondary_types.is_empty(),
            album.release_group.primary_type.as_deref() != Some("Album"),
            album.date.is_empty(),
            album.date.clone(),
            length.abs_diff(question.duration),
        )
    });
    let mut matches: Vec<Match> = Vec::new();
    for (recording, album) in found {
        let is_known = |known: &Match| known.album_id == album.release_group.id;
        if matches.len() < MOST_MATCHES && !matches.iter().any(is_known) {
            matches.push(Match {
                fields: fields(recording, album),
                album_id: album.release_group.id.clone(),
            });
        }
    }
    matches
}

fn fields(recording: &Recording, album: &Release) -> Fields {
    let album_artist = match names(&album.artist_credit) {
        names if names.is_empty() => names_of_recording(recording),
        names => names,
    };
    let mut fields = Fields::from([
        (Field::TITLE, plain(&recording.title)),
        (Field::ARTIST, names_of_recording(recording)),
        (Field::ALBUM, plain(&album.title)),
        (Field::ALBUM_ARTIST, album_artist),
        (Field::DATE, album.date.clone()),
    ]);
    if let Some(disc) = album.media.first() {
        let track = format!("{}/{}", disc.track_offset + 1, disc.track_count);
        fields.insert(Field::TRACK, track);
        if album.track_count > disc.track_count {
            fields.insert(Field::DISC, disc.position.to_string());
        }
    }
    fields.retain(|_, value| !value.is_empty());
    fields
}

fn names_of_recording(recording: &Recording) -> String {
    names(&recording.artist_credit)
}

fn names(credits: &[Credit]) -> String {
    let names: Vec<String> = credits.iter().map(|credit| plain(&credit.name)).collect();
    joined(&names)
}

/// MusicBrainz prefers typographic marks that keyboards and file names lack.
fn plain(text: &str) -> String {
    text.replace(['‘', '’'], "'").replace('‐', "-")
}

fn is_same(found: &str, wanted: &str) -> bool {
    let letters = |text: &str| -> String {
        let letters = text.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    match (letters(found), letters(wanted)) {
        (found_letters, _) if found_letters.is_empty() => found.trim() == wanted.trim(),
        (found, wanted) => found == wanted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str, title: &str, date: &str, kinds: &str) -> String {
        format!(
            r#"{{"title": "{title}", "date": "{date}", "track-count": 24,
                "artist-credit": [{{"name": "Band"}}],
                "release-group": {{"id": "{id}", "primary-type": "Album", "secondary-types": [{kinds}]}},
                "media": [{{"position": 2, "track-count": 12, "track-offset": 5}}]}}"#
        )
    }

    #[test]
    fn the_original_album_comes_before_collections_and_reissues() {
        let albums = [
            album("hits", "Hits", "1990", r#""Compilation""#),
            album("first", "It’s Us", "2015-02-01", ""),
            album("first", "It’s Us", "1997-06-16", ""),
            album("tour", "On Tour", "1998", r#""Live""#),
        ];
        let answer = format!(
            r#"{{"recordings": [{{"title": "Song", "length": 200000,
                "artist-credit": [{{"name": "Band"}}, {{"name": "Guest"}}], "releases": [{}]}}]}}"#,
            albums.join(",")
        );
        let mut question = Question {
            title: "Song (feat. Guest)".into(),
            artist: "Band; Guest".into(),
            duration: Duration::from_secs(200),
            ..Question::default()
        };
        assert_eq!(
            query(&question),
            r#"recording:"Song" AND artist:"Band" AND status:official AND dur:[196000 TO 204000]"#
        );

        let found = matches(serde_json::from_str(&answer).unwrap(), &question);
        assert_eq!(found.len(), 3);
        assert!(is_same("It’s Us", "its us") && !is_same("÷", "+"));
        let expected = Fields::from([
            (Field::TITLE, "Song".into()),
            (Field::ARTIST, "Band; Guest".into()),
            (Field::ALBUM, "It's Us".into()),
            (Field::ALBUM_ARTIST, "Band".into()),
            (Field::DATE, "1997-06-16".into()),
            (Field::TRACK, "6/12".into()),
            (Field::DISC, "2".into()),
        ]);
        assert_eq!(found[0].fields, expected);

        question.album = "hits".into();
        let found = matches(serde_json::from_str(&answer).unwrap(), &question);
        assert_eq!(found[0].album_id, "hits");
    }
}
