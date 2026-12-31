pub mod cover_search;
pub mod ignored;
pub mod view;

use std::rc::Rc;
use std::sync::Arc;

use adrenaline::checkup::approvals::Approval;
use adrenaline::checkup::checks::Issue;
use adrenaline::checkup::covers::{inspect_all, known_covers};
use adrenaline::checkup::disagreements::About;
use adrenaline::checkup::fixes::{Finding, by_song, is_fixable, planned_fixes};
use adrenaline::domain::track::Track;
use adrenaline::editing::plan;
use adrenaline::library::store::{Result, Store};
use slint::ComponentHandle;

use crate::checkup::view::{Checked, Checks, Problem};
use crate::errors::report;
use crate::session::Session;
use crate::task::{Task, Wanted};
use crate::undo::UndoStep;
use crate::wording::song_count;
use crate::{App, Checkup};

const COVERS_AT_ONCE: usize = 128;
const NEW_COVER: &str = "Remove it and look one up online under Tools, or choose another.";

impl Session {
    pub fn connect_checkup(self: &Rc<Self>, app: &App) {
        let checkup = app.global::<Checkup>();
        checkup.on_select_group(self.on_row(|session, group| {
            session.checkup.borrow_mut().select_group(group);
            session.show_checkup();
        }));
        checkup.on_approve(self.on_row(|session, row| {
            let approvals = session.checkup.borrow().approvals_at(row);
            session.approve(approvals);
        }));
        checkup.on_approve_all(self.on(|session| {
            let approvals = session.checkup.borrow().approvable();
            session.ask(
                &format!("Ignore all {}?", approvals.len()),
                "Checkup will not show them anymore. They stay under Ignored, where you can be asked again.",
                "Ignore all",
                move |session| session.approve(approvals),
            );
        }));
        checkup.on_act(self.on_row(|session, row| {
            let finding = session.checkup.borrow().finding_at(row);
            match finding {
                Some(finding) if is_fixable(&finding.1) => session.fix(vec![finding]),
                _ => session.edit_problem(row),
            }
        }));
        let session = self.clone();
        checkup.on_choose(move |row, choice| session.settle(row as usize, choice as usize));
        checkup.on_fix_all(self.on(|session| {
            let findings = session.checkup.borrow().unambiguous();
            session.fix(findings);
        }));
        checkup.on_find_covers(self.on(Self::find_covers));
        checkup.on_stop_finding_covers(self.on(|session| session.finish_finding_covers(true)));
        checkup.on_edit(self.on_row(Self::edit_problem));
    }

    fn edit_problem(&self, row: usize) {
        let checkup = self.checkup.borrow();
        match checkup.problem_at(row) {
            Some(Problem::One((song, issue))) => self.fill_in(song, note_for(issue)),
            Some(Problem::Several(shared)) if shared.about == About::SharedCover => {
                if let Some(album) = shared.options.last() {
                    let note = format!("Is this the cover of {}? {NEW_COVER}", album.value);
                    self.edit_songs_with_note(&album.songs, &note);
                }
            }
            _ => {}
        }
    }

    fn fix(&self, findings: Vec<Finding>) {
        if !findings.is_empty() && !self.is_busy() {
            let summary = format!("Fixed {}", song_count(by_song(&findings).count()));
            let detection = self.detection();
            self.apply_changes(&summary, move || {
                planned_fixes(&findings, &detection.adverts)
            });
        }
    }

    fn settle(&self, row: usize, choice: usize) {
        if self.is_busy() {
            return;
        }
        let (chosen, edits) = {
            let checkup = self.checkup.borrow();
            let Some(Problem::Several(disagreement)) = checkup.problem_at(row) else {
                return;
            };
            let Some(chosen) = disagreement.options.get(choice) else {
                return;
            };
            (chosen.value.clone(), disagreement.settle_on(&chosen.value))
        };
        let summary = format!("“{chosen}” for {}", song_count(edits.len()));
        let (catalog, rules) = (self.catalog(), self.rules());
        self.apply_changes(&summary, move || {
            let library: Vec<&Track> = catalog.tracks().map(Arc::as_ref).collect();
            plan::plan(&library, &edits, &rules)
        });
    }

    fn approve(&self, approvals: Vec<Approval>) {
        let saved = self.with_store("approve", |store| store.approve(&approvals));
        if saved.is_some() && !approvals.is_empty() {
            let message = match approvals.len() {
                1 => "Checkup ignores this from now on".into(),
                count => format!("Checkup ignores these {count} from now on"),
            };
            self.remember_for_undo(UndoStep::Approvals(approvals));
            self.notify_with(&message, "Undo");
            self.refresh_checkup();
            self.refresh_inbox();
        }
    }

    pub fn withdraw(&self, approvals: &[Approval]) {
        self.with_store("take back", |store| store.withdraw(approvals));
        self.refresh_checkup();
        self.refresh_inbox();
    }

    pub fn refresh_checkup(&self) {
        let task = Task::default();
        let wanted = task.wanted();
        *self.checkup_check.borrow_mut() = task;
        let (library, catalog, rules) = (self.library(), self.catalog(), self.rules());
        let thumbnails = self.covers.cache();
        std::thread::spawn(move || {
            let checks = Checks {
                catalog,
                rules,
                thumbnails,
            };
            let checked = library
                .store()
                .and_then(|store| check_library(&store, &checks, &wanted));
            report("checkup", checked);
        });
        self.refresh_ignored();
    }

    pub fn show_checkup(&self) {
        if let Some(app) = self.app.upgrade() {
            self.checkup.borrow().show(&app);
        }
    }
}

/// Shows what is known at once, then looks at the covers of new and changed songs.
fn check_library(store: &Store, checks: &Checks, wanted: &Wanted) -> Result<()> {
    let show = |checked: Checked| {
        wanted.with_session(move |session| {
            session.checkup.borrow_mut().show_checked(checked);
            session.show_checkup();
        });
    };
    let (mut covers, new) = known_covers(store.covers()?, checks.catalog.tracks());
    show(checks.run(&covers, !new.is_empty()));
    for songs in new.chunks(COVERS_AT_ONCE) {
        if !wanted.holds() {
            return Ok(());
        }
        let inspected = inspect_all(songs);
        store.save_covers(&inspected)?;
        covers.extend(inspected.into_iter().map(|(path, _, cover)| (path, cover)));
    }
    if !new.is_empty() {
        show(checks.run(&covers, false));
    }
    Ok(())
}

fn note_for(issue: &Issue) -> &'static str {
    match issue {
        Issue::Missing(_) => "Gaps are filled in from the file name. Check and save.",
        Issue::NoCover => "Choose a cover, or look one up online under Tools.",
        Issue::PoorCover { .. } => NEW_COVER,
        _ => "",
    }
}
