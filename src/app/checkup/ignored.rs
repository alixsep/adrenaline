use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use adrenaline::checkup::approvals::{Approval, ApprovalKind};
use adrenaline::domain::track::Track;
use adrenaline::files::name_of;
use adrenaline::library::catalog::Catalog;
use adrenaline::library::store::{Result, Store};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::errors::report;
use crate::session::{Session, with_session};
use crate::{App, Checkup, RecordRow};

impl Session {
    pub fn connect_ignored(self: &Rc<Self>, app: &App) {
        let checkup = app.global::<Checkup>();
        checkup.on_section_opened(self.on(Self::refresh_ignored));
        checkup.on_ask_again(self.on_row(|session, row| {
            let approval = session.ignored.borrow().get(row).cloned();
            session.withdraw(approval.as_slice());
        }));
        checkup.on_ask_again_about_all(self.on_row(|session, row| {
            let ignored = session.ignored.borrow();
            let Some(kind) = ignored.get(row).map(|approval| approval.kind) else {
                return;
            };
            let alike = ignored.iter().filter(|approval| approval.kind == kind);
            let alike: Vec<Approval> = alike.cloned().collect();
            drop(ignored);
            session.withdraw(&alike);
        }));
    }

    pub fn refresh_ignored(&self) {
        let (library, catalog) = (self.library(), self.catalog());
        std::thread::spawn(move || {
            let read = || ignored(&library.store()?, &catalog);
            let Some((approvals, rows)) = report("ignored problems", read()) else {
                return;
            };
            with_session(move |session| {
                *session.ignored.borrow_mut() = approvals;
                if let Some(app) = session.app.upgrade() {
                    app.global::<Checkup>()
                        .set_ignored(ModelRc::new(VecModel::from(rows)));
                }
            });
        });
    }
}

fn ignored(store: &Store, catalog: &Catalog) -> Result<(Vec<Approval>, Vec<RecordRow>)> {
    let songs: HashMap<&Path, &Track> = catalog
        .tracks()
        .map(|song| (song.path.as_path(), Arc::as_ref(song)))
        .collect();
    let mut approvals = store.approvals()?;
    approvals.sort_by(|a, b| (a.kind as u8, &a.value).cmp(&(b.kind as u8, &b.value)));
    let rows = approvals
        .chunk_by(|a, b| a.kind == b.kind)
        .flat_map(|alike| {
            let heading = format!("{}  {}", heading(alike[0].kind), alike.len());
            alike
                .iter()
                .enumerate()
                .map(move |(index, approval)| (index, approval, heading.clone()))
        })
        .map(|(index, approval, heading)| RecordRow {
            heading: if index == 0 {
                heading.into()
            } else {
                "".into()
            },
            action: "Ask again".into(),
            ..describe(approval, &songs)
        })
        .collect();
    Ok((approvals, rows))
}

fn heading(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::AlbumArtist => "Another album artist",
        ApprovalKind::Filename => "Filenames kept as they are",
        ApprovalKind::ArtistKeptWhole => "Artist names that stay in one piece",
        ApprovalKind::Bitrate => "Low quality",
        ApprovalKind::Duplicate => "Duplicates",
        ApprovalKind::NoCover => "No cover art",
        ApprovalKind::CoverDiffers => "A cover of their own",
        ApprovalKind::PoorCover => "Small or uneven covers",
        ApprovalKind::Difference => "Different on purpose",
        ApprovalKind::LeftOutOfInbox => "Left out of the Inbox",
        ApprovalKind::Guests => "Guests in the title",
        ApprovalKind::Junk => "Tags kept as they are",
        ApprovalKind::DoubtfulAdvert => "Not an advert",
        ApprovalKind::OnlyInFilename => "Artists only the filename mentions",
    }
}

fn describe(approval: &Approval, songs: &HashMap<&Path, &Track>) -> RecordRow {
    let value = &approval.value;
    if !approval.kind.is_of_file() {
        return RecordRow {
            title: value.into(),
            ..RecordRow::default()
        };
    }
    let path = Path::new(value);
    let Some(song) = songs.get(path) else {
        return RecordRow {
            title: name_of(path).into(),
            note: value.into(),
            ..RecordRow::default()
        };
    };
    RecordRow {
        title: song.tags.title.as_str().into(),
        subtitle: song.tags.artists.join(", ").into(),
        note: name_of(path).into(),
        ..RecordRow::default()
    }
}
