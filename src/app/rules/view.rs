use adrenaline::checkup::checks::Rules;
use adrenaline::checkup::inbox::{Item, try_out};
use adrenaline::domain::words::{Advert, Handling, Role, Word, Words};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::editor::show_row;
use crate::inbox::view::described;
use crate::{App, DetectionWords, WordRow};

pub const ROLES: [Role; 5] = [
    Role::Guest,
    Role::Between,
    Role::Advert,
    Role::Source,
    Role::NoName,
];

pub fn group_names() -> ModelRc<SharedString> {
    let names = ROLES.map(|role| SharedString::from(name_of(role)));
    ModelRc::new(VecModel::from_iter(names))
}

pub fn show(app: &App, role: Role, words: &Words, rules: &Rules) {
    let page = app.global::<DetectionWords>();
    let handlings = role.handlings();
    let names = handlings
        .iter()
        .map(|handling| handling_name(*handling, handlings));
    page.set_handlings(ModelRc::new(VecModel::from_iter(names)));
    let (explanation, hint) = explained(role);
    page.set_explanation(explanation.into());
    page.set_hint(hint.into());
    page.set_is_changed(words.is_changed(role));
    let rows = words.all(role).map(|word| WordRow {
        handling: handlings
            .iter()
            .position(|known| *known == word.handling)
            .map_or(-1, |row| row as i32),
        is_own: !word.is_built_in(),
        example: example(&word, rules).into(),
        text: word.text.into(),
    });
    let rows: Vec<WordRow> = rows.collect();
    let shown = page.get_words();
    if shown.row_count() != rows.len() {
        page.set_words(ModelRc::new(VecModel::from(rows)));
        return;
    }
    for (index, row) in rows.into_iter().enumerate() {
        show_row(&shown, index, row);
    }
}

pub fn show_trial(app: &App, rules: &Rules) {
    let page = app.global::<DetectionWords>();
    let name = page.get_trial();
    let outcome = match name.trim() {
        "" => "See what happens to it with the words below.".into(),
        name => capitalized(&outcome(name, rules)),
    };
    page.set_outcome(outcome.into());
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.clone()).collect()
}

fn name_of(role: Role) -> &'static str {
    match role {
        Role::Guest => "Guests",
        Role::Between => "Between artists",
        Role::Advert => "Adverts",
        Role::Source => "Good links",
        Role::NoName => "Not guests",
    }
}

fn handling_name(handling: Handling, all: &[Handling]) -> SharedString {
    match handling {
        Handling::Off => "Off",
        Handling::Ask => "Ask me",
        Handling::Automatic if all.contains(&Handling::Ask) => "Automatic",
        Handling::Automatic => "On",
    }
    .into()
}

fn explained(role: Role) -> (&'static str, &'static str) {
    match role {
        Role::Guest => (
            "What stands in front of a guest. With a bracket, it only counts inside brackets.",
            "Such as (with//",
        ),
        Role::Between => ("What stands between two artists.", "Such as versus"),
        Role::Advert => (
            "What could be an advert: starts of links, website endings, whole websites or phrases.",
            "Such as example.com",
        ),
        Role::Source => (
            "Links to these websites say where a song is from, so they stay in its details.",
            "Such as mixcloud.com",
        ),
        Role::NoName => (
            "Words that make a guest doubtful, so you are asked first.",
            "Such as cover",
        ),
    }
}

/// What really happens to a song that has this word in its name.
fn example(word: &Word, rules: &Rules) -> String {
    let text = &word.text;
    let sample = match word.role {
        Role::Source => {
            return match word.handling {
                Handling::Off => format!("You are asked about links to {text} like any other"),
                _ => format!("Links to {text} stay"),
            };
        }
        Role::Guest => match word.without_bracket() {
            Some(bare) => format!("Nova - Song ({bare} Kai)"),
            None => format!("Nova - Song {text} Kai"),
        },
        Role::Between => format!("Nova {text} Kai - Song").replace(" ,", ","),
        Role::Advert => match word.advert() {
            Advert::LinkStart => format!("Nova - Song [{text}new.site]"),
            Advert::WebsiteEnding => format!("Nova - Song [songs{text}]"),
            Advert::Website | Advert::Phrase => format!("Nova - Song {text}"),
        },
        Role::NoName => format!("Nova - Song (feat. Kai {text})"),
    };
    let outcome = outcome(&sample, rules);
    match outcome.starts_with(char::is_lowercase) {
        true => format!("“{sample}” {outcome}"),
        false => format!("“{sample}”: {outcome}"),
    }
}

fn outcome(name: &str, rules: &Rules) -> String {
    let Some(item) = try_out(name, rules) else {
        return String::new();
    };
    let questions = described(&item.concerns);
    let written = written(&item);
    match (written == name, questions.is_empty()) {
        (true, true) => "stays as it is".into(),
        (true, false) => questions,
        (false, true) => format!("becomes “{written}”"),
        (false, false) => format!("becomes “{written}”. {questions}"),
    }
}

fn written(Item { tags, .. }: &Item) -> String {
    format!("{} - {}", tags.artists.join(", "), tags.title)
}
