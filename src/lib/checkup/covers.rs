use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::imageops::thumbnail;
use image::{DynamicImage, GenericImageView, Pixel, RgbImage};
use rayon::prelude::*;

use super::approvals::ApprovalKind;
use super::checks::{Issue, Rules};
use crate::domain::track::{Track, TrackId};
use crate::library::groups::Group;
use crate::library::store::FileStamp;
use crate::library::{scanner, tags};

const LOOK_SIZE: u32 = 8;
const SAMPLES: u32 = 16 * LOOK_SIZE;
/// Copies of a picture differ by up to 2 on average, other pictures by 7 or more, unless both are nearly black.
const LARGEST_DIFFERENCE: u32 = 3;
const LEAST_CONTRAST: u32 = 20;
const CONTRAST_PER_DIFFERENCE: u32 = 40;
const SMALLEST_SIDE: u32 = 300;
const LONGEST_SIDE_PERCENT: u32 = 110;
const PICTURES_AT_ONCE: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cover {
    Missing,
    /// Some players do not show it because its description in the file is incomplete.
    Malformed,
    Picture(Picture),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub look: Look,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    fn of(picture: &[u8]) -> Option<Self> {
        let picture = image::load_from_memory(picture).ok()?;
        Some(Self {
            look: Look::of(&picture),
            width: picture.width(),
            height: picture.height(),
        })
    }

    pub fn is_small(&self) -> bool {
        self.width.min(self.height) < SMALLEST_SIDE
    }

    fn is_square(&self) -> bool {
        let (short, long) = (self.width.min(self.height), self.width.max(self.height));
        long * 100 <= short * LONGEST_SIDE_PERCENT
    }
}

/// A tiny version of a picture, so that copies in other sizes or qualities count as the same.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Look(pub Vec<u8>);

impl Look {
    fn of(picture: &DynamicImage) -> Self {
        let samples = RgbImage::from_fn(SAMPLES, SAMPLES, |x, y| {
            let x = x * picture.width() / SAMPLES;
            let y = y * picture.height() / SAMPLES;
            picture.get_pixel(x, y).to_rgb()
        });
        Self(thumbnail(&samples, LOOK_SIZE, LOOK_SIZE).into_raw())
    }

    /// Added up over all colours of all pixels.
    fn difference(&self, other: &Self) -> u32 {
        let pairs = self.0.iter().zip(&other.0);
        pairs.map(|(&a, &b)| u32::from(a.abs_diff(b))).sum()
    }

    fn resembles(&self, other: &Self) -> bool {
        self.difference(other) <= LARGEST_DIFFERENCE * self.0.len() as u32
    }

    fn contrast(&self) -> u32 {
        let (darkest, brightest) = (self.0.iter().min(), self.0.iter().max());
        u32::from(brightest.unwrap_or(&0) - darkest.unwrap_or(&0))
    }

    /// Stricter than being alike, since dark covers of different albums hardly differ.
    fn is_surely(&self, other: &Self) -> bool {
        self.resembles(other)
            && self.difference(other) * CONTRAST_PER_DIFFERENCE
                <= self.contrast() * self.0.len() as u32
    }
}

/// Songs with the same number have the same cover. Those that are too plain to tell have none.
pub fn same_pictures(
    songs: &[Arc<Track>],
    covers: &HashMap<PathBuf, Cover>,
) -> HashMap<TrackId, usize> {
    let mut numbers: HashMap<&Look, usize> = HashMap::new();
    let mut known: Vec<&Look> = Vec::new();
    let mut found = HashMap::new();
    for song in songs {
        let Some(Cover::Picture(Picture { look, .. })) = covers.get(&song.path) else {
            continue;
        };
        if look.contrast() < LEAST_CONTRAST {
            continue;
        }
        let number = *numbers.entry(look).or_insert_with(|| {
            let same = known.iter().position(|other| other.is_surely(look));
            same.unwrap_or_else(|| {
                known.push(look);
                known.len() - 1
            })
        });
        found.insert(song.id, number);
    }
    found
}

/// Splits off the songs whose cover was never looked at in their current state.
pub fn known_covers<'a>(
    mut stored: HashMap<PathBuf, (FileStamp, Cover)>,
    songs: impl Iterator<Item = &'a Arc<Track>>,
) -> (HashMap<PathBuf, Cover>, Vec<Arc<Track>>) {
    let mut known = HashMap::new();
    let mut new = Vec::new();
    for song in songs {
        match stored.remove(&song.path) {
            Some((stamp, cover)) if stamp == FileStamp::from(&**song) => {
                known.insert(song.path.clone(), cover);
            }
            _ => new.push(song.clone()),
        }
    }
    (known, new)
}

/// Decodes few pictures at a time because large ones take a lot of memory.
pub fn inspect_all(songs: &[Arc<Track>]) -> Vec<(PathBuf, FileStamp, Cover)> {
    let inspected = |song: &Arc<Track>| {
        let stamp = scanner::stamp(&song.path)?;
        Some((song.path.clone(), stamp, inspect(&song.path)?))
    };
    rayon::ThreadPoolBuilder::new()
        .num_threads(PICTURES_AT_ONCE)
        .build()
        .map(|pool| pool.install(|| songs.par_iter().filter_map(inspected).collect()))
        .unwrap_or_default()
}

fn inspect(song: &Path) -> Option<Cover> {
    let Some(cover) = tags::read_embedded_cover(song).ok()? else {
        return Some(Cover::Missing);
    };
    Some(match Picture::of(&cover.picture) {
        None => Cover::Missing,
        Some(_) if cover.is_malformed => Cover::Malformed,
        Some(picture) => Cover::Picture(picture),
    })
}

pub struct CoverChecker<'a> {
    rules: &'a Rules,
    covers: &'a HashMap<PathBuf, Cover>,
    differing: HashMap<TrackId, &'a Path>,
}

impl<'a> CoverChecker<'a> {
    pub fn new(rules: &'a Rules, albums: &'a [Group], covers: &'a HashMap<PathBuf, Cover>) -> Self {
        Self {
            rules,
            covers,
            differing: albums
                .iter()
                .flat_map(|album| differing(album, covers))
                .collect(),
        }
    }

    pub fn check(&self, track: &Track) -> Option<Issue> {
        let approved = |kind| self.rules.approves(kind, &track.path);
        match self.covers.get(&track.path)? {
            Cover::Missing => (!approved(ApprovalKind::NoCover)).then_some(Issue::NoCover),
            Cover::Malformed => Some(Issue::MalformedCover),
            Cover::Picture(picture) => {
                let differing = self.differing.get(&track.id);
                let differing = differing.filter(|_| !approved(ApprovalKind::CoverDiffers));
                if let Some(of) = differing {
                    let of = of.to_path_buf();
                    return Some(Issue::CoverDiffers { of });
                }
                let is_poor = picture.is_small() || !picture.is_square();
                (is_poor && !approved(ApprovalKind::PoorCover)).then(|| Issue::PoorCover {
                    picture: picture.clone(),
                })
            }
        }
    }
}

/// Songs that look unlike the cover most of their album shares.
fn differing<'a>(album: &'a Group, covers: &HashMap<PathBuf, Cover>) -> Vec<(TrackId, &'a Path)> {
    let mut looks: Vec<(&Look, Vec<&'a Track>)> = Vec::new();
    for track in &album.tracks {
        let Some(Cover::Picture(Picture { look, .. })) = covers.get(&track.path) else {
            continue;
        };
        match looks.iter_mut().find(|(known, _)| known.resembles(look)) {
            Some((_, songs)) => songs.push(track),
            None => looks.push((look, vec![track])),
        }
    }
    looks.sort_by_key(|(_, songs)| std::cmp::Reverse(songs.len()));
    let Some(((_, shared), others)) = looks.split_first() else {
        return Vec::new();
    };
    others
        .iter()
        .flat_map(|(_, songs)| songs)
        .map(|song| (song.id, shared[0].path.as_path()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::approvals::Approval;
    use crate::checkup::checks::Standards;
    use crate::domain::track::Tags;
    use crate::library::groups::{Grouping, group};

    fn cover(shade: u8, width: u32, height: u32) -> Cover {
        let look = Look([shade, 255 - shade].repeat(96));
        let picture = Picture {
            look,
            width,
            height,
        };
        Cover::Picture(picture)
    }

    #[test]
    fn covers_unlike_their_album_or_of_poor_quality_are_reported() {
        let song = |id: TrackId, album: &str| {
            Arc::new(Track {
                id,
                path: format!("/m/{id}.mp3").into(),
                tags: Tags {
                    album: album.into(),
                    artists: vec!["Someone".into()],
                    ..Tags::default()
                },
                ..Track::default()
            })
        };
        let songs = [1, 2, 3].map(|id| song(id, "Album"));
        let singles = [song(4, "Small"), song(5, "Wide"), song(6, "Nearly square")];
        let tracks: Vec<_> = songs.iter().chain(&singles).collect();
        let covers = [
            cover(0, 600, 600),
            cover(2, 600, 600),
            cover(10, 600, 600),
            cover(20, 132, 132),
            cover(30, 800, 600),
            cover(40, 640, 600),
        ];
        let paths = tracks.iter().map(|track| track.path.clone());
        let covers = paths.zip(covers).collect();
        let albums = group(Grouping::Album, tracks.iter().copied());
        let found = |approvals: &[Approval]| -> Vec<(TrackId, Issue)> {
            let approvals = approvals.iter().cloned();
            let rules = Rules::new(Standards::default(), Arc::default(), approvals);
            let checker = CoverChecker::new(&rules, &albums, &covers);
            let issue_of = |track: &&Arc<Track>| Some((track.id, checker.check(track)?));
            tracks.iter().filter_map(issue_of).collect()
        };
        let all = found(&[]);
        let of = PathBuf::from("/m/1.mp3");
        assert_eq!(all[0], (3, Issue::CoverDiffers { of }));
        assert!(matches!(
            all[1..],
            [(4, Issue::PoorCover { .. }), (5, Issue::PoorCover { .. })]
        ));
        let approved = [
            Approval::of_file(ApprovalKind::CoverDiffers, &songs[2].path),
            Approval::of_file(ApprovalKind::PoorCover, &singles[0].path),
            Approval::of_file(ApprovalKind::PoorCover, &singles[1].path),
        ];
        assert!(found(&approved).is_empty());
    }
}
