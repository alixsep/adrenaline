use std::path::Path;
use std::sync::{Arc, Mutex};

use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use super::ICON;
use crate::errors::report;
use crate::session::{Session, with_session};
use crate::tray::{Act, Entry};

type Acts = Arc<Mutex<Vec<Act>>>;

pub struct TrayIcon {
    icon: tray_icon::TrayIcon,
    /// What each line of the menu does, found by its number.
    acts: Acts,
}

impl TrayIcon {
    pub fn new(_: &Path, title: String, entries: Vec<Entry>) -> anyhow::Result<Self> {
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_resource(ICON, None)?)
            .with_menu_on_left_click(false)
            .build()?;
        let acts = Acts::default();
        listen_to_menu(acts.clone());
        listen_to_icon();
        let tray = Self { icon, acts };
        tray.show(title, entries);
        Ok(tray)
    }

    pub fn show(&self, title: String, entries: Vec<Entry>) {
        let mut acts = Vec::new();
        let lines: Vec<_> = entries.iter().map(|entry| line(entry, &mut acts)).collect();
        let Some(menu) = report("tray", Menu::with_items(&borrowed(&lines))) else {
            return;
        };
        *self.acts.lock().unwrap() = acts;
        self.icon.set_menu(Some(Box::new(menu)));
        report("tray", self.icon.set_tooltip(Some(title)));
    }
}

fn listen_to_menu(acts: Acts) {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let number = event.id.as_ref().parse::<usize>().ok();
        let act = number.and_then(|number| acts.lock().unwrap().get(number).cloned());
        if let Some(act) = act {
            with_session(move |session| act(session));
        }
    })));
}

fn listen_to_icon() {
    TrayIconEvent::set_event_handler(Some(|event| {
        if let TrayIconEvent::Click {
            button,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            match button {
                MouseButton::Left => with_session(Session::show_window),
                MouseButton::Middle => with_session(Session::play_or_pause),
                MouseButton::Right => {}
            }
        }
    }));
}

fn line(entry: &Entry, acts: &mut Vec<Act>) -> Box<dyn IsMenuItem> {
    let mut number = |act: &Act| {
        acts.push(act.clone());
        (acts.len() - 1).to_string()
    };
    match entry {
        Entry::Separator => Box::new(PredefinedMenuItem::separator()),
        Entry::Action { label, act, .. } => Box::new(MenuItem::with_id(
            number(act),
            without_access_key(label),
            true,
            None,
        )),
        Entry::Switch {
            label, is_on, act, ..
        } => Box::new(CheckMenuItem::with_id(
            number(act),
            label,
            true,
            *is_on,
            None,
        )),
        Entry::Choice {
            label,
            options,
            chosen,
            ..
        } => {
            let options = options.iter().enumerate().map(|(index, (label, act))| {
                let label = without_access_key(label);
                let is_chosen = index == *chosen;
                let line = CheckMenuItem::with_id(number(act), label, true, is_chosen, None);
                Box::new(line) as Box<dyn IsMenuItem>
            });
            submenu(label, options.collect())
        }
        Entry::Menu { label, entries, .. } => submenu(
            label,
            entries.iter().map(|entry| line(entry, acts)).collect(),
        ),
    }
}

fn submenu(label: &str, lines: Vec<Box<dyn IsMenuItem>>) -> Box<dyn IsMenuItem> {
    let submenu = Submenu::new(label, !lines.is_empty());
    report("tray", submenu.append_items(&borrowed(&lines)));
    Box::new(submenu)
}

fn borrowed(lines: &[Box<dyn IsMenuItem>]) -> Vec<&dyn IsMenuItem> {
    lines.iter().map(|line| &**line).collect()
}

fn without_access_key(label: &str) -> String {
    label.replace('&', "&&")
}
