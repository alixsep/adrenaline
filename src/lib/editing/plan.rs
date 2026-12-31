use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::draft::SongEdit;
use crate::checkup::checks::{Checker, Rules};
use crate::domain::track::Track;
use crate::files::safe_filename;
use crate::library::journal::{PlannedChange, is_free};

pub fn plan(library: &[&Track], edits: &[SongEdit], rules: &Rules) -> Vec<PlannedChange> {
    let edits: HashMap<&Path, &SongEdit> = edits
        .iter()
        .map(|edit| (edit.path.as_path(), edit))
        .collect();
    let edited: Vec<Track> = library
        .iter()
        .map(|track| {
            let mut track = Track::clone(track);
            if let Some(edit) = edits.get(track.path.as_path()) {
                edit.tags.apply_to(&mut track.tags);
            }
            track
        })
        .collect();
    let before = Checker::new(rules, library.iter().copied());
    let after = Checker::new(rules, &edited);
    let mut taken = HashSet::new();
    library
        .iter()
        .zip(&edited)
        .filter_map(|(track, edited)| {
            let edit = edits.get(track.path.as_path())?;
            let extension = track.path.extension().unwrap_or_default();
            let chosen_name = edit
                .name
                .as_ref()
                .map(|name| format!("{}.{}", safe_filename(name), extension.to_string_lossy()));
            let name_by_rule = || {
                let earlier = before.expected_filename(track)?;
                let follows_rule = track.path.file_name() == Some(earlier.as_ref());
                let name = after.expected_filename(edited).filter(|_| follows_rule)?;
                let path = track.path.with_file_name(name);
                (is_free(&path, &track.path) && taken.insert(path.clone())).then_some(path)
            };
            let result = chosen_name
                .map(|name| track.path.with_file_name(name))
                .or_else(name_by_rule)
                .unwrap_or_else(|| track.path.clone());
            Some(PlannedChange {
                original: track.path.clone(),
                result,
                edit: edit.tags.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::domain::track::Tags;
    use crate::library::fields::Field;
    use crate::library::tags::TagEdit;

    #[test]
    fn names_that_follow_the_rule_keep_following_it_and_others_stay() {
        let track = |path: &str, artist: &str, title: &str| Track {
            path: path.into(),
            tags: Tags {
                title: title.into(),
                artists: vec![artist.into()],
                album: "Album".into(),
                ..Tags::default()
            },
            ..Track::default()
        };
        let songs = [
            track("/music/A - Sogn.mp3", "A", "Sogn"),
            track("/music/my favourite.mp3", "A", "Other"),
            track("/music/A - Third.mp3", "A", "Third"),
        ];
        let retitled = |song: &Track, name: Option<&str>| SongEdit {
            path: song.path.clone(),
            tags: TagEdit::default().with(Field::TITLE, "Song"),
            name: name.map(str::to_owned),
        };
        let edits = [
            retitled(&songs[0], None),
            retitled(&songs[1], None),
            retitled(&songs[2], Some("01: Mine")),
        ];
        let library: Vec<&Track> = songs.iter().collect();
        let results: Vec<PathBuf> = plan(&library, &edits, &Rules::default())
            .into_iter()
            .map(|change| change.result)
            .collect();
        assert_eq!(
            results,
            [
                PathBuf::from("/music/A - Song.mp3"),
                PathBuf::from("/music/my favourite.mp3"),
                PathBuf::from("/music/01_ Mine.mp3")
            ]
        );
    }
}
