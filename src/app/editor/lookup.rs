use std::path::{Path, PathBuf};

use adrenaline::editing::draft::SongDraft;
use adrenaline::editing::lookup::{self, Match, PAUSE, Question, SERVICE};
use adrenaline::editing::patterns::Pattern;
use adrenaline::library::adverts::Adverts;
use adrenaline::library::fields::Field;
use adrenaline::library::tags::{self, CoverEdit, TagEdit, read_cover};

use crate::menus::{Action, Subject, line};
use crate::session::{Session, with_session};
use crate::task::{Task, Wanted};

const FILE_NAMES: &str = "{artist} - {title}";

impl Session {
    /// One song offers its albums to choose from, several only get their gaps filled.
    pub fn look_up(&self) {
        let songs: Vec<SongDraft> = match self.editing.borrow().as_ref() {
            Some(editing) => editing.chosen_songs().cloned().collect(),
            None => return,
        };
        let task = Task::default();
        let wanted = task.wanted();
        *self.lookup.borrow_mut() = Some(task);
        self.notify("Looking online…");
        std::thread::spawn(move || match songs.as_slice() {
            [song] => {
                let (path, question) = question_about(song);
                offer_matches(path, &question, &wanted);
            }
            _ => fill_gaps(songs, &wanted),
        });
    }

    fn show_matches(&self, path: &Path, found: Vec<Match>) {
        let lines = found.iter().enumerate().map(|(index, found)| {
            let value = |field| found.fields.get(&field).map_or("", String::as_str);
            let year = value(Field::DATE).split('-').next().unwrap_or_default();
            line(value(Field::ALBUM), Action::UseMatch(index)).hinted(year)
        });
        let lines = lines.collect();
        let mut place = None;
        if let Some(editing) = self.editing.borrow_mut().as_mut()
            && editing.only_song().is_some_and(|song| song.path == path)
        {
            place = Some(editing.tools_place);
            editing.matches = found;
        }
        if let Some(place) = place {
            let subject = Subject::named("Which album?", SERVICE);
            self.open_menu(lines, subject, place);
        }
    }

    pub fn use_match(&self, index: usize) {
        let chosen = self.editing.borrow().as_ref().and_then(|editing| {
            let song = editing.only_song()?.clone();
            Some((song, editing.matches.get(index)?.clone()))
        });
        let Some((song, found)) = chosen else { return };
        let fields = found.fields.clone();
        let edit = TagEdit {
            fields,
            cover: None,
        };
        self.edit_song_in_draft(&song.path, &edit);
        std::thread::spawn(move || {
            if let Some(cover) = missing_cover(&song, &found) {
                let edit = TagEdit {
                    cover: Some(cover),
                    ..TagEdit::default()
                };
                with_session(move |session| {
                    let is_untouched = |now: &SongDraft| now.cover() == song.cover();
                    if session.is_in_draft(&song.path, is_untouched) {
                        session.edit_song_in_draft(&song.path, &edit);
                    }
                });
            }
        });
    }

    fn fill_gaps_of(&self, path: &Path, found: &Match, cover: Option<CoverEdit>) {
        let missing = |song: &SongDraft| {
            let mut fields = found.fields.clone();
            fields.retain(|field, _| song.value(field).trim().is_empty());
            fields
        };
        let edit = self.editing.borrow().as_ref().and_then(|editing| {
            let song = editing.song_at(path)?;
            let cover = cover.filter(|_| !matches!(song.cover(), Some(CoverEdit::Replace(_))));
            Some(TagEdit {
                fields: missing(song),
                cover,
            })
        });
        if let Some(edit) = edit {
            self.edit_song_in_draft(path, &edit);
        }
    }

    fn is_in_draft(&self, path: &Path, fits: impl Fn(&SongDraft) -> bool) -> bool {
        let editing = self.editing.borrow();
        let song = editing.as_ref().and_then(|editing| editing.song_at(path));
        song.is_some_and(fits)
    }
}

fn question_about(song: &SongDraft) -> (PathBuf, Question) {
    let from_name = Pattern::new(FILE_NAMES)
        .read(&song.path)
        .unwrap_or_default();
    let known = |field: Field| match song.value(&field).trim() {
        "" => from_name.get(&field).cloned().unwrap_or_default(),
        value => value.to_owned(),
    };
    let question = Question {
        title: known(Field::TITLE),
        artist: known(Field::ARTIST),
        album: known(Field::ALBUM),
        ..Question::default()
    };
    (song.path.clone(), question)
}

fn ask(path: &Path, question: &Question) -> Result<Vec<Match>, ureq::Error> {
    let duration = tags::read(path, &Adverts::default())
        .unwrap_or_default()
        .audio
        .duration;
    lookup::find(&Question {
        duration,
        ..question.clone()
    })
}

/// A cover that is about to be removed makes room for another.
fn missing_cover(song: &SongDraft, found: &Match) -> Option<CoverEdit> {
    let is_missing = match song.cover() {
        Some(edit) => *edit == CoverEdit::Remove,
        None => read_cover(&song.path).is_none(),
    };
    is_missing
        .then(|| lookup::find_cover(found))?
        .map(|cover| CoverEdit::Replace(cover.into()))
}

fn offer_matches(path: PathBuf, question: &Question, wanted: &Wanted) {
    let found = ask(&path, question);
    wanted.with_session(move |session| match found {
        Ok(found) if found.is_empty() => session.notify("No album with this song was found."),
        Ok(found) => {
            session.dismiss_notice();
            session.show_matches(&path, found);
        }
        Err(ureq::Error::StatusCode(_)) => {
            session.notify(&format!("{SERVICE} is busy. Try again in a moment."));
        }
        Err(_) => session.notify(&unreachable()),
    });
}

fn fill_gaps(songs: Vec<SongDraft>, wanted: &Wanted) {
    let total = songs.len();
    let mut found_count = 0;
    for (index, song) in songs.into_iter().enumerate() {
        let (path, question) = question_about(&song);
        if !wanted.holds() {
            return;
        }
        let best = match ask(&path, &question) {
            Ok(found) => found.into_iter().next(),
            Err(ureq::Error::StatusCode(_)) => None,
            Err(_) => {
                wanted.with_session(|session| session.notify(&unreachable()));
                return;
            }
        };
        let cover = best.as_ref().and_then(|best| missing_cover(&song, best));
        found_count += usize::from(best.is_some());
        wanted.with_session(move |session| {
            if let Some(best) = best {
                session.fill_gaps_of(&path, &best, cover);
            }
            session.notify(&match index + 1 {
                done if done == total => {
                    format!("Found {found_count} of {total} online. Check and save.")
                }
                done => format!("Looked up {done} of {total}"),
            });
        });
        std::thread::sleep(PAUSE);
    }
}

fn unreachable() -> String {
    format!("{SERVICE} could not be reached.")
}
