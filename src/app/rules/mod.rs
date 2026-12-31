mod view;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::checkup::checks::{Rules, Standards};
use adrenaline::checkup::detection::Detection;
use adrenaline::domain::words::{Role, Word, Words};
use slint::{ComponentHandle, TimerMode};

use crate::session::{Session, with_session};
use crate::{App, DetectionWords};
use view::ROLES;

const WORDS_QUIET_PERIOD: Duration = Duration::from_secs(2);

/// What the library asks for, the same on every computer that shares it.
#[derive(Default)]
pub struct LibraryRules {
    pub standards: Standards,
    words: Words,
    detection: Arc<Detection>,
}

impl Session {
    pub fn connect_rules(self: &Rc<Self>, app: &App) {
        let page = app.global::<DetectionWords>();
        page.set_groups(view::group_names());
        page.on_open_group(self.on_row(|session, _| session.show_words()));
        page.on_try_out(self.on_text(|session, _| session.show_trial()));
        let session = self.clone();
        page.on_handle(move |row, chosen| session.handle_word(row as usize, chosen as usize));
        page.on_forget(self.on_row(|session, row| {
            if let Some(word) = session.word_at(row) {
                session.change_words(|words| words.forget(&word));
            }
        }));
        page.on_forget_changes(self.on(|session| {
            let role = session.opened_role();
            session.ask(
                "Go back to the usual words?",
                "Your own words in this list are removed, and the others work as they did at first.",
                "Go back",
                move |session| session.change_words(|words| words.forget_changes(role)),
            );
        }));
        page.on_add(self.on(Self::add_word));
        self.read_rules();
        self.show_standards();
    }

    pub fn rules(&self) -> Rules {
        let rules = self.library_rules.borrow();
        Rules::new(
            rules.standards.clone(),
            rules.detection.clone(),
            self.approvals(),
        )
    }

    pub fn detection(&self) -> Arc<Detection> {
        self.library_rules.borrow().detection.clone()
    }

    /// Tells whether anything is different from before.
    pub fn read_rules(&self) -> bool {
        let stored = self.with_store("rules", |store| Ok((store.standards()?, store.words()?)));
        let Some((standards, words)) = stored else {
            return false;
        };
        let standards = standards.unwrap_or_default();
        let mut rules = self.library_rules.borrow_mut();
        if rules.standards == standards && rules.words == words {
            return false;
        }
        *rules = LibraryRules {
            standards,
            detection: Arc::new(Detection::new(&words)),
            words,
        };
        true
    }

    pub fn show_rules(&self) {
        self.show_standards();
        self.show_words();
    }

    pub fn change_standards(&self, change: impl FnOnce(&mut Standards)) {
        let mut standards = self.library_rules.borrow().standards.clone();
        change(&mut standards);
        self.with_store("rules", |store| store.save_standards(&standards));
        self.follow_rules();
    }

    fn change_words(&self, change: impl FnOnce(&mut Words)) {
        let mut words = self.library_rules.borrow().words.clone();
        change(&mut words);
        let reads_again = self.with_store("words", |store| store.save_words(&words));
        self.follow_rules();
        if reads_again == Some(true) {
            self.reading_timer
                .start(TimerMode::SingleShot, WORDS_QUIET_PERIOD, || {
                    with_session(|session| {
                        session.rescan();
                        session.read_inbox_again();
                    });
                });
        }
    }

    fn follow_rules(&self) {
        self.read_rules();
        self.show_rules();
        self.refresh_checkup();
        self.refresh_inbox();
    }

    fn opened_role(&self) -> Role {
        let opened = self
            .app
            .upgrade()
            .map(|app| app.global::<DetectionWords>().get_group());
        let role = opened.and_then(|row| ROLES.get(usize::try_from(row).ok()?));
        *role.unwrap_or(&ROLES[0])
    }

    fn word_at(&self, row: usize) -> Option<Word> {
        let rules = self.library_rules.borrow();
        rules.words.all(self.opened_role()).nth(row)
    }

    fn handle_word(&self, row: usize, chosen: usize) {
        let Some(mut word) = self.word_at(row) else {
            return;
        };
        if let Some(handling) = word.role.handlings().get(chosen) {
            word.handling = *handling;
            self.change_words(|words| words.handle(word));
        }
    }

    fn add_word(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<DetectionWords>();
        let mut words = self.library_rules.borrow().words.clone();
        match words.add(self.opened_role(), &page.get_new_word()) {
            Ok(_) => {
                self.change_words(|known| *known = words);
                page.set_new_word("".into());
            }
            Err(error) => self.notify(&format!("{error}.")),
        }
    }

    fn show_words(&self) {
        if let Some(app) = self.app.upgrade() {
            let rules = self.library_rules.borrow();
            view::show(&app, self.opened_role(), &rules.words, &rules.rules_alone());
        }
        self.show_trial();
    }

    fn show_trial(&self) {
        if let Some(app) = self.app.upgrade() {
            view::show_trial(&app, &self.rules());
        }
    }
}

impl LibraryRules {
    fn rules_alone(&self) -> Rules {
        Rules::new(self.standards.clone(), self.detection.clone(), [])
    }
}
