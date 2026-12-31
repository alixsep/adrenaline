use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::checks::{Issue, Rules, Standards};
use super::detection::Detection;
use crate::domain::track::Track;
use crate::files::name_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKind {
    AlbumArtist,
    Filename,
    ArtistKeptWhole,
    Bitrate,
    Duplicate,
    NoCover,
    CoverDiffers,
    PoorCover,
    Difference,
    LeftOutOfInbox,
    Guests,
    Junk,
    DoubtfulAdvert,
    OnlyInFilename,
}

impl ApprovalKind {
    pub const ALL: [Self; 14] = [
        Self::AlbumArtist,
        Self::Filename,
        Self::ArtistKeptWhole,
        Self::Bitrate,
        Self::Duplicate,
        Self::NoCover,
        Self::CoverDiffers,
        Self::PoorCover,
        Self::Difference,
        Self::LeftOutOfInbox,
        Self::Guests,
        Self::Junk,
        Self::DoubtfulAdvert,
        Self::OnlyInFilename,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AlbumArtist => "album-artist",
            Self::Filename => "filename",
            Self::ArtistKeptWhole => "artist-kept-whole",
            Self::Bitrate => "bitrate",
            Self::Duplicate => "duplicate",
            Self::NoCover => "no-cover",
            Self::CoverDiffers => "cover-differs",
            Self::PoorCover => "poor-cover",
            Self::Difference => "difference",
            Self::LeftOutOfInbox => "left-out-of-inbox",
            Self::Guests => "guests",
            Self::Junk => "junk",
            Self::DoubtfulAdvert => "doubtful-advert",
            Self::OnlyInFilename => "only-in-filename",
        }
    }

    /// Whether it approves one file rather than a name or a spelling.
    pub fn is_of_file(self) -> bool {
        !matches!(
            self,
            Self::Filename | Self::ArtistKeptWhole | Self::Difference
        )
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Approval {
    pub kind: ApprovalKind,
    pub value: String,
}

impl Approval {
    pub fn of_file(kind: ApprovalKind, path: &Path) -> Self {
        let value = path.to_string_lossy().into_owned();
        Self { kind, value }
    }
}

pub fn approvals_for(track: &Track, issue: &Issue) -> Vec<Approval> {
    let of_file = |kind| vec![Approval::of_file(kind, &track.path)];
    let (kind, values) = match issue {
        Issue::AlbumArtistDiffers => return of_file(ApprovalKind::AlbumArtist),
        Issue::LowBitrate { .. } => return of_file(ApprovalKind::Bitrate),
        Issue::Duplicate { .. } => return of_file(ApprovalKind::Duplicate),
        Issue::NoCover => return of_file(ApprovalKind::NoCover),
        Issue::CoverDiffers { .. } => return of_file(ApprovalKind::CoverDiffers),
        Issue::PoorCover { .. } => return of_file(ApprovalKind::PoorCover),
        Issue::GuestsInTitle { .. } => return of_file(ApprovalKind::Guests),
        Issue::Junk { .. } => return of_file(ApprovalKind::Junk),
        Issue::DoubtfulAdvert { .. } => return of_file(ApprovalKind::DoubtfulAdvert),
        Issue::OnlyInFilename { .. } => return of_file(ApprovalKind::OnlyInFilename),
        Issue::ArtistsNotSplit { .. } => {
            (ApprovalKind::ArtistKeptWhole, track.tags.artists.clone())
        }
        Issue::OneOrSeveral { name, .. } => (ApprovalKind::ArtistKeptWhole, vec![name.clone()]),
        Issue::WrongFilename { .. } => (ApprovalKind::Filename, vec![name_of(&track.path)]),
        Issue::Missing(_) | Issue::MalformedCover => return Vec::new(),
    };
    values
        .into_iter()
        .map(|value| Approval { kind, value })
        .collect()
}

impl Rules {
    pub fn new(
        standards: Standards,
        detection: Arc<Detection>,
        approvals: impl IntoIterator<Item = Approval>,
    ) -> Self {
        let mut rules = Self {
            standards,
            detection,
            artists_kept_whole: HashSet::new(),
            approved_filenames: HashSet::new(),
            approved_differences: HashSet::new(),
            approved_files: HashSet::new(),
        };
        for Approval { kind, value } in approvals {
            match kind {
                ApprovalKind::Filename => rules.approved_filenames.insert(value),
                ApprovalKind::ArtistKeptWhole => rules.artists_kept_whole.insert(value),
                ApprovalKind::Difference => rules.approved_differences.insert(value),
                _ => rules.approved_files.insert((kind, PathBuf::from(value))),
            };
        }
        rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::checks::Checker;
    use crate::domain::track::Tags;
    use crate::library::store::Store;

    #[test]
    fn approving_an_issue_silences_it_after_a_restart() {
        let track = Track {
            path: "/m/Pete, Bas - Song.mp3".into(),
            tags: Tags {
                title: "Song".into(),
                artists: vec!["Pete & Bas".into()],
                album: "Album".into(),
                track_number: Some(1),
                ..Tags::default()
            },
            ..Track::default()
        };
        let store = Store::in_memory().unwrap();
        let issues = |store: &Store| {
            let rules = Rules::new(
                Standards::default(),
                Arc::default(),
                store.approvals().unwrap(),
            );
            Checker::new(&rules, [&track]).check(&track)
        };
        let before = issues(&store);
        assert_eq!(before.len(), 1);
        store.approve(&approvals_for(&track, &before[0])).unwrap();
        let expected = "Pete & Bas - Song.mp3".to_owned();
        assert_eq!(issues(&store), [Issue::WrongFilename { expected }]);

        store.withdraw(&store.approvals().unwrap()).unwrap();
        assert_eq!(issues(&store), before);
    }
}
