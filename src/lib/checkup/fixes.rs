use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::checks::{Issue, clean_edit, without_doubtful, without_junk};
use super::guests::Credited;
use crate::domain::track::{Tags, Track};
use crate::library::adverts::{Adverts, Certainty};
use crate::library::artwork::embeddable;
use crate::library::fields::{Field, joined};
use crate::library::journal::PlannedChange;
use crate::library::tags::{self, CoverEdit, TagEdit};

pub type Finding = (Arc<Track>, Issue);

pub fn by_song(findings: &[Finding]) -> impl Iterator<Item = &[Finding]> {
    findings.chunk_by(|(a, _), (b, _)| a.id == b.id)
}

pub fn planned_fixes(findings: &[Finding], adverts: &Adverts) -> Vec<PlannedChange> {
    by_song(findings)
        .filter_map(|findings| fix_for(findings, adverts))
        .collect()
}

fn fix_for(findings: &[Finding], adverts: &Adverts) -> Option<PlannedChange> {
    let (track, _) = findings.first()?;
    let tags = &track.tags;
    let mut fix = PlannedChange {
        original: track.path.clone(),
        result: track.path.clone(),
        edit: TagEdit::default(),
    };
    for (_, issue) in findings {
        match issue {
            Issue::ArtistsNotSplit { suggested } => {
                let fields = &mut fix.edit.fields;
                if tags.album_artists == tags.artists {
                    fields.insert(Field::ALBUM_ARTIST, joined(suggested));
                }
                fields.insert(Field::ARTIST, joined(suggested));
            }
            Issue::AlbumArtistDiffers => {
                let fields = &mut fix.edit.fields;
                fields
                    .entry(Field::ALBUM_ARTIST)
                    .or_insert_with(|| joined(&tags.artists));
            }
            Issue::OneOrSeveral { split, .. } => {
                fix.edit.fields.extend(clean_edit(tags, split).fields);
            }
            Issue::GuestsInTitle { song, filename } => {
                let edit = &mut fix.edit;
                edit.fields.extend(credits(tags, song).fields);
                if tags.album_artists == tags.artists {
                    let artists = joined(&tags.artists);
                    let main = song.artists.iter().filter(|name| artists.contains(*name));
                    let main: Vec<String> = main.cloned().collect();
                    if main != tags.album_artists && !main.is_empty() {
                        edit.fields.insert(Field::ALBUM_ARTIST, joined(&main));
                    }
                }
                rename(&mut fix.result, filename.as_deref());
            }
            Issue::Junk { fields, filename } => {
                let clean = clean_edit(tags, &without_junk(tags, adverts)).fields;
                let others = adverts.cleaned_fields(&track.path, Certainty::Certain);
                for (field, value) in others.into_iter().chain(clean) {
                    if fields.contains(&field) {
                        fix.edit.fields.entry(field).or_insert(value);
                    }
                }
                rename(&mut fix.result, filename.as_deref());
            }
            Issue::DoubtfulAdvert { fields, .. } => {
                let clean = clean_edit(tags, &without_doubtful(tags, adverts)).fields;
                let others = adverts.cleaned_fields(&track.path, Certainty::Possible);
                let edits = others.into_iter().chain(clean);
                fix.edit
                    .fields
                    .extend(edits.filter(|(field, _)| fields.contains(field)));
            }
            Issue::OnlyInFilename { suggested, .. } => {
                fix.edit.fields.insert(Field::ARTIST, joined(suggested));
            }
            Issue::WrongFilename { expected } => fix.result.set_file_name(expected),
            Issue::MalformedCover => fix.edit.cover = cover_of(&track.path),
            Issue::CoverDiffers { of } => fix.edit.cover = cover_of(of),
            Issue::Missing(_)
            | Issue::LowBitrate { .. }
            | Issue::Duplicate { .. }
            | Issue::NoCover
            | Issue::PoorCover { .. } => {}
        }
    }
    (fix.result != fix.original || !fix.edit.is_empty()).then_some(fix)
}

pub(super) fn credits(tags: &Tags, song: &Credited) -> TagEdit {
    let credited = Tags {
        title: song.title.clone(),
        album: song.album.clone(),
        artists: song.artists.clone(),
        ..tags.clone()
    };
    clean_edit(tags, &credited)
}

fn rename(path: &mut PathBuf, filename: Option<&str>) {
    if let Some(filename) = filename {
        path.set_file_name(filename);
    }
}

fn cover_of(song: &Path) -> Option<CoverEdit> {
    let picture = embeddable(tags::read_cover(song)?)?;
    Some(CoverEdit::Replace(picture.into()))
}

pub fn is_fixable(issue: &Issue) -> bool {
    is_unambiguous(issue)
        || matches!(
            issue,
            Issue::AlbumArtistDiffers
                | Issue::CoverDiffers { .. }
                | Issue::GuestsInTitle { .. }
                | Issue::DoubtfulAdvert { .. }
                | Issue::OnlyInFilename { .. }
                | Issue::OneOrSeveral { .. }
        )
}

pub fn is_unambiguous(issue: &Issue) -> bool {
    matches!(
        issue,
        Issue::ArtistsNotSplit { .. }
            | Issue::Junk { .. }
            | Issue::WrongFilename { .. }
            | Issue::MalformedCover
    ) || matches!(issue, Issue::GuestsInTitle { song, .. } if song.is_certain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::approvals::{Approval, ApprovalKind};
    use crate::checkup::checks::{Checker, Rules, Standards};
    use crate::checkup::detection::Detection;
    use crate::domain::words::{Role, Words};

    #[test]
    fn tags_and_filename_are_fixed_together() {
        let song = Arc::new(Track {
            path: "/m/A - Song (feat. B) [www.x.com].mp3".into(),
            tags: Tags {
                title: "Song (feat. B) [www.x.com]".into(),
                artists: vec!["A".into()],
                album_artists: vec!["A".into()],
                album: "Album".into(),
                track_number: Some(1),
                ..Tags::default()
            },
            ..Track::default()
        });
        let mut words = Words::default();
        words.add(Role::Advert, "x.com").unwrap();
        let detection = Arc::new(Detection::new(&words));
        let rules = Rules::new(Standards::default(), detection, []);
        let issues = Checker::new(&rules, [song.as_ref()]).check(&song);
        let findings: Vec<Finding> = issues.into_iter().map(|i| (song.clone(), i)).collect();
        let fixes = planned_fixes(&findings, &rules.detection.adverts);
        assert_eq!(fixes[0].result, Path::new("/m/A, B - Song.mp3"));

        let mut fixed = Track::clone(&song);
        fixed.path.clone_from(&fixes[0].result);
        fixes[0].edit.apply_to(&mut fixed.tags);
        assert_eq!(fixed.tags.title, "Song");
        assert_eq!(fixed.tags.artists, ["A", "B"]);
        let left = Checker::new(&rules, [&fixed]).check(&fixed);
        assert!(!left.iter().any(is_fixable), "{left:?}");
    }

    #[test]
    fn songs_on_two_albums_keep_the_album_in_their_name() {
        let song = |id, album: &str| {
            Arc::new(Track {
                id,
                path: format!("/m/A - Song (feat. B) (from {album}).mp3").into(),
                tags: Tags {
                    title: "Song (feat. B)".into(),
                    artists: vec!["A".into()],
                    album: album.into(),
                    track_number: Some(1),
                    ..Tags::default()
                },
                ..Track::default()
            })
        };
        let library = [song(1, "One"), song(2, "Two")];
        let approved = Approval {
            kind: ApprovalKind::Filename,
            value: "A - Song (feat. B) (from One).mp3".into(),
        };
        let rules = Rules::new(Standards::default(), Arc::default(), [approved]);
        let checker = Checker::new(&rules, library.iter().map(Arc::as_ref));
        let check = |song: &Arc<Track>| {
            let issues = checker.check(song);
            let findings: Vec<Finding> = issues.into_iter().map(|i| (song.clone(), i)).collect();
            planned_fixes(&findings, &Adverts::default())
                .remove(0)
                .result
        };
        assert_eq!(
            check(&library[0]),
            Path::new("/m/A, B - Song (from One).mp3")
        );
        assert_eq!(
            check(&library[1]),
            Path::new("/m/A, B - Song (from Two).mp3")
        );
    }

    #[test]
    fn every_order_of_fixes_leads_to_the_same_song() {
        let song = |filename: &str, artist: &str, title: &str| Track {
            path: format!("/m/{filename}.mp3").into(),
            tags: Tags {
                title: title.into(),
                album: "Album".into(),
                artists: vec![artist.into()],
                album_artists: vec![artist.into()],
                track_number: Some(1),
                ..Tags::default()
            },
            ..Track::default()
        };
        let rules = Rules::default();
        let fix_in_order = |mut song: Track, mut order: usize| {
            loop {
                let mut issues = Checker::new(&rules, [&song]).check(&song);
                issues.retain(is_fixable);
                if issues.is_empty() {
                    return (song.path, song.tags.title, song.tags.artists);
                }
                let issue = issues.swap_remove(order % issues.len());
                order /= 3;
                let fix = planned_fixes(&[(Arc::new(song.clone()), issue)], &Adverts::default())
                    .remove(0);
                song.path = fix.result;
                fix.edit.apply_to(&mut song.tags);
            }
        };
        let cases = [
            ("A x B - sad (ft. C)", "A", "sad (ft. C)"),
            ("A x B - sad (ft. C)", "A & B", "sad (ft. C) [www.x.com]"),
            ("01. A, B - sad (feat. C)", "A", "sad"),
            ("A & B - x", "A", "sad\u{200b} (feat. C)"),
        ];
        for (filename, artist, title) in cases {
            for order in 0..27 {
                let (path, title, artists) = fix_in_order(song(filename, artist, title), order);
                let named = (path.to_str().unwrap(), title.as_str());
                assert_eq!(named, ("/m/A, B, C - sad.mp3", "sad"), "{filename} {order}");
                assert_eq!(artists, ["A", "B", "C"]);
            }
        }
    }
}
