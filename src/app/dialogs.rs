use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::thread;

use adrenaline::files::name_of;
use rfd::FileDialog;

use crate::session::{Session, with_session};

pub struct Kind {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

pub fn choose_folder(title: &str, then: impl FnOnce(&Session, PathBuf) + Send + 'static) {
    let dialog = FileDialog::new().set_title(title);
    thread::spawn(move || {
        if let Some(folder) = dialog.pick_folder() {
            with_session(move |session| then(session, folder));
        }
    });
}

pub fn choose_files(
    title: &str,
    kind: &Kind,
    then: impl FnOnce(&Session, Vec<PathBuf>) + Send + 'static,
) {
    let dialog = asking_for(title, kind);
    thread::spawn(move || {
        if let Some(files) = dialog.pick_files() {
            with_session(move |session| then(session, files));
        }
    });
}

pub fn choose_file(
    title: &str,
    kind: &Kind,
    folder: Option<&Path>,
    then: impl FnOnce(&Session, PathBuf) + Send + 'static,
) {
    let mut dialog = asking_for(title, kind);
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    thread::spawn(move || {
        if let Some(file) = dialog.pick_file() {
            with_session(move |session| then(session, file));
        }
    });
}

pub fn read_file<T: Send + 'static, E: Display>(
    title: &str,
    kind: &Kind,
    read: impl FnOnce(&Path) -> Result<T, E> + Send + 'static,
    then: impl FnOnce(&Session, &str, T) + Send + 'static,
) {
    let dialog = asking_for(title, kind);
    thread::spawn(move || {
        let Some(file) = dialog.pick_file() else {
            return;
        };
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        match read(&file) {
            Ok(contents) => {
                let name = name.into_owned();
                with_session(move |session| then(session, &name, contents));
            }
            Err(error) => notify(format!("Could not read {name}: {error}")),
        }
    });
}

pub fn save_file<E: Display>(
    title: &str,
    kind: &Kind,
    name: &str,
    write: impl FnOnce(&Path) -> Result<(), E> + Send + 'static,
) {
    let dialog = asking_for(title, kind).set_file_name(name);
    thread::spawn(move || {
        let Some(file) = dialog.save_file() else {
            return;
        };
        let name = name_of(&file);
        notify(match write(&file) {
            Ok(()) => format!("Saved as {name}"),
            Err(error) => format!("Could not save {name}: {error}"),
        });
    });
}

fn asking_for(title: &str, kind: &Kind) -> FileDialog {
    let dialog = FileDialog::new().set_title(title);
    dialog.add_filter(kind.name, kind.extensions)
}

fn notify(message: String) {
    with_session(move |session| session.notify(&message));
}
