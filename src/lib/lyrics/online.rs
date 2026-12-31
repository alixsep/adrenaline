use serde::Deserialize;

use crate::domain::track::Track;
use crate::online::agent;

const SERVICE: &str = "https://lrclib.net/api/search";
const LARGEST_DIFFERENCE_SECONDS: f64 = 3.0;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

pub fn find(track: &Track) -> Result<Option<String>, ureq::Error> {
    let artist = track.tags.artists.first().map_or("", String::as_str);
    let entries: Vec<Entry> = agent()
        .get(SERVICE)
        .query("track_name", &track.tags.title)
        .query("artist_name", artist)
        .call()?
        .body_mut()
        .read_json()?;
    Ok(best(entries, track.audio.duration.as_secs_f64()))
}

fn best(entries: Vec<Entry>, seconds: f64) -> Option<String> {
    let difference = |entry: &Entry| (entry.duration.unwrap_or(f64::MAX) - seconds).abs();
    let mut close: Vec<Entry> = entries
        .into_iter()
        .filter(|entry| difference(entry) <= LARGEST_DIFFERENCE_SECONDS)
        .collect();
    close.sort_by(|a, b| difference(a).total_cmp(&difference(b)));
    let timed = close.iter().find_map(|entry| entry.synced_lyrics.clone());
    timed.or_else(|| close.into_iter().find_map(|entry| entry.plain_lyrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_timed_lyrics_and_ignores_other_recordings() {
        let entry = |duration, synced: Option<&str>| Entry {
            duration: Some(duration),
            synced_lyrics: synced.map(str::to_owned),
            plain_lyrics: Some("plain".into()),
        };
        let live = entry(260.0, Some("live"));
        let exact = entry(200.0, None);
        let near = entry(201.5, Some("timed"));
        let found = best(vec![live.clone(), exact, near], 200.0);
        assert_eq!(found.as_deref(), Some("timed"));
        assert_eq!(best(vec![live], 200.0), None);
    }
}
