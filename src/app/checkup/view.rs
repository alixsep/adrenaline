use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use adrenaline::checkup::approvals::{Approval, ApprovalKind, approvals_for};
use adrenaline::checkup::checks::{Checker, Issue, Rules};
use adrenaline::checkup::covers::{Cover, CoverChecker};
use adrenaline::checkup::disagreements::{self, About, Disagreement};
use adrenaline::checkup::fixes::{Finding, by_song, is_fixable, is_unambiguous};
use adrenaline::domain::track::{Track, TrackId};
use adrenaline::files::name_of;
use adrenaline::library::artwork::{Thumbnail, ThumbnailCache};
use adrenaline::library::catalog::Catalog;
use adrenaline::library::fields::Field;
use adrenaline::library::groups::Grouping;
use adrenaline::library::store::FileStamp;
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use crate::covers::{shrunk, to_image};
use crate::inbox::view::{doubtful_advert, field_name};
use crate::wording::song_count;
use crate::{App, Checkup, FindingChoice, FindingGroup, FindingRow};

type Group = (&'static str, fn(&Problem) -> bool);

const GROUPS: [Group; 12] = [
    ("All", |_| true),
    (
        "Names",
        |problem| matches!(problem, Problem::Several(several) if is_about_name(several)),
    ),
    (
        "Albums",
        |problem| matches!(problem, Problem::Several(several) if is_about_album(several)),
    ),
    ("Missing tags", |problem| {
        matches!(problem, Problem::One((_, Issue::Missing(_))))
    }),
    ("Duplicates", |problem| {
        matches!(problem, Problem::One((_, Issue::Duplicate { .. })))
    }),
    ("Artists", |problem| {
        matches!(
            problem,
            Problem::One((
                _,
                Issue::ArtistsNotSplit { .. } | Issue::OneOrSeveral { .. }
            ))
        )
    }),
    ("Guests", |problem| {
        matches!(problem, Problem::One((_, Issue::GuestsInTitle { .. })))
    }),
    ("Junk", |problem| {
        matches!(
            problem,
            Problem::One((_, Issue::Junk { .. } | Issue::DoubtfulAdvert { .. }))
        )
    }),
    ("Album artist", |problem| {
        matches!(problem, Problem::One((_, Issue::AlbumArtistDiffers)))
    }),
    ("Filenames", |problem| {
        matches!(
            problem,
            Problem::One((
                _,
                Issue::WrongFilename { .. } | Issue::OnlyInFilename { .. }
            ))
        )
    }),
    ("Quality", |problem| {
        matches!(problem, Problem::One((_, Issue::LowBitrate { .. })))
    }),
    ("Covers", |problem| {
        matches!(
            problem,
            Problem::One((
                _,
                Issue::NoCover
                    | Issue::MalformedCover
                    | Issue::CoverDiffers { .. }
                    | Issue::PoorCover { .. }
            )) | Problem::Several(Disagreement {
                about: About::SharedCover,
                ..
            })
        )
    }),
];
const COMPARED_COVER: f32 = 36.0;
/// A compilation can have as many album artists as songs.
const MOST_ALBUM_ARTISTS: usize = 4;

/// Something to decide, about one song or about several that disagree.
pub enum Problem {
    One(Finding),
    Several(Disagreement),
}

#[derive(Default)]
pub struct CheckupView {
    problems: Vec<Problem>,
    covers: HashMap<PathBuf, Image>,
    group: usize,
    songs: usize,
    is_unfinished: bool,
}

pub struct Checks {
    pub catalog: Arc<Catalog>,
    pub rules: Rules,
    pub thumbnails: ThumbnailCache,
}

pub struct Checked {
    problems: Vec<Problem>,
    compared: Vec<(PathBuf, Thumbnail)>,
    songs: usize,
    is_unfinished: bool,
}

impl Checks {
    pub fn run(&self, covers: &HashMap<PathBuf, Cover>, is_unfinished: bool) -> Checked {
        let tracks = || self.catalog.tracks();
        let checker = Checker::new(&self.rules, tracks().map(Arc::as_ref));
        let albums = self.catalog.groups(Grouping::Album);
        let cover_checker = CoverChecker::new(&self.rules, albums, covers);
        let issues_of = |track: &Arc<Track>| {
            let mut issues = checker.check(track);
            issues.extend(cover_checker.check(track));
            let track = track.clone();
            issues.into_iter().map(move |issue| (track.clone(), issue))
        };
        let songs: Vec<Arc<Track>> = tracks().cloned().collect();
        let disagreements = disagreements::find(&songs, covers, &self.rules);
        let waiting: HashSet<TrackId> = disagreements
            .iter()
            .filter(|disagreement| disagreement.is_about_filenames())
            .flat_map(Disagreement::songs)
            .map(|song| song.id)
            .collect();
        let mut findings: Vec<Finding> = tracks().flat_map(issues_of).collect();
        findings.retain(|(song, issue)| {
            !(matches!(issue, Issue::WrongFilename { .. }) && waiting.contains(&song.id))
        });
        Checked {
            compared: self.compared_covers(&findings),
            problems: disagreements
                .into_iter()
                .map(Problem::Several)
                .chain(findings.into_iter().map(Problem::One))
                .collect(),
            songs: self.catalog.len(),
            is_unfinished,
        }
    }

    fn compared_covers(&self, findings: &[Finding]) -> Vec<(PathBuf, Thumbnail)> {
        let mut compared: HashSet<&Path> = HashSet::new();
        for (track, issue) in findings {
            if let Issue::CoverDiffers { of } = issue {
                compared.extend([&*track.path, of]);
            }
        }
        let load = |track: &Arc<Track>| {
            let thumbnail = self
                .thumbnails
                .load(&track.path, FileStamp::from(&**track))?;
            Some((track.path.clone(), thumbnail))
        };
        let tracks = self.catalog.tracks();
        tracks
            .filter(|track| compared.contains(&*track.path))
            .filter_map(load)
            .collect()
    }
}

impl CheckupView {
    pub fn show_checked(&mut self, checked: Checked) {
        self.covers = checked
            .compared
            .iter()
            .map(|(path, cover)| (path.clone(), to_image(cover)))
            .collect();
        self.problems = checked.problems;
        self.songs = checked.songs;
        self.is_unfinished = checked.is_unfinished;
    }

    pub fn select_group(&mut self, position: usize) {
        self.group = self
            .visible_groups()
            .get(position)
            .map_or(0, |&(group, _)| group);
    }

    pub fn approvals_at(&self, row: usize) -> Vec<Approval> {
        self.problem_at(row).map(approvals).unwrap_or_default()
    }

    pub fn finding_at(&self, row: usize) -> Option<Finding> {
        match self.problem_at(row)? {
            Problem::One(finding) => Some(finding.clone()),
            Problem::Several(_) => None,
        }
    }

    pub fn problem_at(&self, row: usize) -> Option<&Problem> {
        self.visible().nth(row)
    }

    pub fn unambiguous(&self) -> Vec<Finding> {
        self.visible()
            .filter_map(|problem| match problem {
                Problem::One(finding) if is_unambiguous(&finding.1) => Some(finding.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn without_cover(&self) -> Vec<Arc<Track>> {
        self.visible()
            .filter_map(|problem| match problem {
                Problem::One((song, Issue::NoCover)) if !song.tags.album.is_empty() => {
                    Some(song.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// Everything in the opened group, as long as it is not simply every problem there is.
    pub fn approvable(&self) -> Vec<Approval> {
        match self.shown_group() {
            0 => Vec::new(),
            _ => self.visible().flat_map(approvals).collect(),
        }
    }

    pub fn show(&self, app: &App) {
        let page = app.global::<Checkup>();
        page.set_fixable(by_song(&self.unambiguous()).count() as i32);
        page.set_lacking_covers(self.without_cover().len() as i32);
        page.set_approvable(self.approvable().len() as i32);
        let groups = self.visible_groups();
        let selected = groups
            .iter()
            .position(|&(group, _)| group == self.group)
            .unwrap_or(0);
        let rows: Vec<FindingRow> = self
            .visible()
            .map(|problem| match problem {
                Problem::One((track, issue)) => self.row(track, issue, app),
                Problem::Several(disagreement) => row_of_choices(disagreement),
            })
            .collect();
        page.set_rows(ModelRc::new(VecModel::from(rows)));
        page.set_group(selected as i32);
        page.set_groups(ModelRc::new(VecModel::from_iter(groups.into_iter().map(
            |(group, count)| FindingGroup {
                name: GROUPS[group].0.into(),
                count: count as i32,
            },
        ))));
        let total = self.problems.len();
        page.set_badge(if total == 0 {
            "".into()
        } else {
            total.to_string().into()
        });
        page.set_summary(match total {
            _ if self.is_unfinished => "Looking at the covers of new songs…".into(),
            0 => format!("{} songs checked.", self.songs).into(),
            _ if self
                .visible()
                .all(|found| matches!(found, Problem::Several(_))) =>
            {
                "Pick the right one for all songs.".into()
            }
            _ => format!("{total} to review in {} songs.", self.songs).into(),
        });
    }

    fn visible(&self) -> impl Iterator<Item = &Problem> {
        let group = self.shown_group();
        self.problems
            .iter()
            .filter(move |problem| GROUPS[group].1(problem))
    }

    fn shown_group(&self) -> usize {
        match self.count(self.group) {
            0 => 0,
            _ => self.group,
        }
    }

    fn visible_groups(&self) -> Vec<(usize, usize)> {
        (0..GROUPS.len())
            .map(|group| (group, self.count(group)))
            .filter(|&(_, count)| count > 0)
            .collect()
    }

    fn count(&self, group: usize) -> usize {
        self.problems
            .iter()
            .filter(|problem| GROUPS[group].1(problem))
            .count()
    }

    fn row(&self, track: &Track, issue: &Issue, app: &App) -> FindingRow {
        let (problem, detail) = describe(track, issue);
        let cover_of = |path: &Path| {
            let cover = self.covers.get(path);
            cover.map_or_else(Image::default, |cover| shrunk(cover, app, COMPARED_COVER))
        };
        let (cover, album_cover) = match issue {
            Issue::CoverDiffers { of } => (cover_of(&track.path), cover_of(of)),
            _ => Default::default(),
        };
        FindingRow {
            title: track.tags.title.as_str().into(),
            artist: track.tags.artists.join(", ").into(),
            problem: problem.into(),
            detail: detail.into(),
            compares_covers: matches!(issue, Issue::CoverDiffers { .. }),
            cover,
            album_cover,
            action: match issue {
                Issue::Missing(_) => "Fill in".into(),
                Issue::NoCover => "Add cover".into(),
                Issue::PoorCover { .. } => "New cover".into(),
                Issue::DoubtfulAdvert { .. } => "Remove".into(),
                Issue::OneOrSeveral { .. } => "Several".into(),
                _ if is_fixable(issue) => "Fix".into(),
                _ => "".into(),
            },
            approval: match issue {
                Issue::DoubtfulAdvert { .. } => "Keep".into(),
                Issue::OneOrSeveral { .. } => "One artist".into(),
                _ if approvals_for(track, issue).is_empty() => "".into(),
                _ => "Ignore".into(),
            },
            choices: ModelRc::default(),
        }
    }
}

fn is_about_name(disagreement: &Disagreement) -> bool {
    matches!(
        disagreement.about,
        About::Artist | About::Genre | About::AlbumTitle
    )
}

fn is_about_album(disagreement: &Disagreement) -> bool {
    matches!(disagreement.about, About::AlbumArtist | About::Year)
}

fn approvals(problem: &Problem) -> Vec<Approval> {
    match problem {
        Problem::One((track, issue)) => approvals_for(track, issue),
        Problem::Several(disagreement) => vec![Approval {
            kind: ApprovalKind::Difference,
            value: disagreement.description(),
        }],
    }
}

fn row_of_choices(disagreement: &Disagreement) -> FindingRow {
    let count = disagreement.present().count();
    let problem = match disagreement.about {
        About::Artist => format!("Artist, written {count} ways"),
        About::Genre => format!("Genre, written {count} ways"),
        About::AlbumTitle => format!("Album, written {count} ways"),
        About::AlbumArtist => format!("One album shown as {count}"),
        About::SharedCover => "Same cover. Is this one album?".into(),
        About::Year if count > 1 => "One album, different years".into(),
        About::Year => {
            let without = song_count(disagreement.without.len());
            format!("Album with {without} missing the year")
        }
    };
    let shown = match disagreement.about {
        About::AlbumArtist => MOST_ALBUM_ARTISTS,
        _ => usize::MAX,
    };
    let choices = disagreement.options.iter().take(shown);
    let choices = choices.map(|option| FindingChoice {
        value: option.value.as_str().into(),
        songs: option.songs.len() as i32,
    });
    FindingRow {
        title: disagreement.subject.as_str().into(),
        artist: problem.into(),
        choices: ModelRc::new(VecModel::from_iter(choices)),
        approval: "Ignore".into(),
        action: match disagreement.about {
            About::SharedCover => "New cover".into(),
            _ => "".into(),
        },
        ..FindingRow::default()
    }
}

fn describe(track: &Track, issue: &Issue) -> (String, String) {
    let tags = &track.tags;
    let filename = || name_of(&track.path);
    match issue {
        Issue::Missing(field) => (format!("The {} is missing", field_name(*field)), filename()),
        Issue::LowBitrate { actual, minimum } => (
            format!("{actual} kbps, below your {minimum} kbps minimum"),
            filename(),
        ),
        Issue::ArtistsNotSplit { suggested } => (
            "Several artists are written as one".into(),
            format!("Suggested: {}", suggested.join(" · ")),
        ),
        Issue::OneOrSeveral { name, split } => (
            format!("{name} could be one artist or several"),
            format!("Suggested: {}", split.artists.join(" · ")),
        ),
        Issue::GuestsInTitle { song, .. } => (
            "Guests belong to the artists, not in the title".into(),
            format!("Suggested: {} by {}", song.title, song.artists.join(" · ")),
        ),
        Issue::OnlyInFilename { names, suggested } => (
            format!("Only the filename mentions {}", names.join(" · ")),
            format!("Suggested artists: {}", suggested.join(" · ")),
        ),
        Issue::Junk { fields, .. } => {
            let labels: Vec<&str> = fields.iter().map(Field::label).collect();
            (
                "There are adverts or invisible characters in the tags".into(),
                format!("In: {}", labels.join(", ")),
            )
        }
        Issue::DoubtfulAdvert { names, fields } => (doubtful_advert(names, fields), filename()),
        Issue::AlbumArtistDiffers => (
            "The album artist is not the song artist".into(),
            format!(
                "{}  →  {}",
                tags.album_artists.join(", "),
                tags.artists.join(", ")
            ),
        ),
        Issue::WrongFilename { expected } => (
            "The filename does not match the tags".into(),
            format!("Suggested: {expected}"),
        ),
        Issue::Duplicate { of } => (
            "You already have this song".into(),
            of.display().to_string(),
        ),
        Issue::NoCover => ("There is no cover art".into(), filename()),
        Issue::PoorCover { picture } => {
            let size = format!("{} × {} pixels", picture.width, picture.height);
            let problem = if picture.is_small() {
                "The cover is too small to look sharp"
            } else {
                "The cover is not square"
            };
            (problem.into(), size)
        }
        Issue::MalformedCover => (
            "Some players cannot show this cover".into(),
            "Fixing stores the same picture properly".into(),
        ),
        Issue::CoverDiffers { of } => (
            "The cover is unlike the rest of the album".into(),
            format!("Fixing uses the cover of {}", name_of(of)),
        ),
    }
}
