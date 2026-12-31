use std::fs;
use std::path::{Path, PathBuf};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Category, Orientation, ToolTip, Tray};

use crate::session::{Session, with_session};
use crate::tray::{Act, Entry};

const ICON_NAME: &str = "adrenaline-symbolic";
const ICON: &str = include_str!("../../../assets/adrenaline-symbolic.svg");
const VOLUME_STEP: f32 = 0.04;

pub struct TrayIcon(Handle<Panel>);

/// Names its icon instead of sending a picture, so the desktop draws it sharp and in the colour of the panel.
struct Panel {
    icons: PathBuf,
    title: String,
    entries: Vec<Entry>,
}

impl TrayIcon {
    /// The panel can appear later than Adrenaline when both start with the computer.
    pub fn new(icons: &Path, title: String, entries: Vec<Entry>) -> anyhow::Result<Self> {
        fs::create_dir_all(icons)?;
        fs::write(icons.join(ICON_NAME).with_extension("svg"), ICON)?;
        let panel = Panel {
            icons: icons.to_owned(),
            title,
            entries,
        };
        let is_starting = crate::autostart::starts_in_tray();
        Ok(Self(panel.assume_sni_available(is_starting).spawn()?))
    }

    pub fn show(&self, title: String, entries: Vec<Entry>) {
        self.0.update(move |panel| {
            panel.title = title;
            panel.entries = entries;
        });
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.0.shutdown().wait();
    }
}

impl Tray for Panel {
    fn id(&self) -> String {
        "adrenaline".into()
    }

    fn title(&self) -> String {
        "Adrenaline".into()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn icon_name(&self) -> String {
        ICON_NAME.into()
    }

    fn icon_theme_path(&self) -> String {
        self.icons.to_string_lossy().into_owned()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.title.clone(),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32) {
        with_session(Session::show_window);
    }

    fn secondary_activate(&mut self, _: i32, _: i32) {
        with_session(Session::play_or_pause);
    }

    fn scroll(&mut self, delta: i32, _: Orientation) {
        let change = VOLUME_STEP * delta.signum() as f32;
        with_session(move |session| session.change_volume(change));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.entries.iter().map(item).collect()
    }
}

fn item(entry: &Entry) -> MenuItem<Panel> {
    match entry {
        Entry::Separator => MenuItem::Separator,
        Entry::Action { label, icon, act } => standard(label, icon, act),
        Entry::Switch {
            label,
            icon,
            is_on,
            act,
        } => CheckmarkItem {
            label: (*label).into(),
            icon_name: (*icon).into(),
            checked: *is_on,
            activate: run(act),
            ..CheckmarkItem::default()
        }
        .into(),
        Entry::Choice {
            label,
            icon,
            options,
            chosen,
        } => {
            let acts: Vec<Act> = options.iter().map(|(_, act)| act.clone()).collect();
            let options = options.iter().map(|(label, _)| RadioItem {
                label: without_access_key(label),
                ..RadioItem::default()
            });
            let group = RadioGroup {
                selected: *chosen,
                select: Box::new(move |_, index| {
                    let act = acts[index].clone();
                    with_session(move |session| act(session));
                }),
                options: options.collect(),
            };
            submenu(label, icon, vec![group.into()])
        }
        Entry::Menu {
            label,
            icon,
            entries,
        } => submenu(label, icon, entries.iter().map(item).collect()),
    }
}

fn standard(label: &str, icon: &str, act: &Act) -> MenuItem<Panel> {
    StandardItem {
        label: without_access_key(label),
        icon_name: icon.into(),
        activate: run(act),
        ..StandardItem::default()
    }
    .into()
}

fn submenu(label: &str, icon: &str, submenu: Vec<MenuItem<Panel>>) -> MenuItem<Panel> {
    SubMenu {
        label: label.into(),
        icon_name: icon.into(),
        enabled: !submenu.is_empty(),
        submenu,
        ..SubMenu::default()
    }
    .into()
}

fn run(act: &Act) -> Box<dyn Fn(&mut Panel) + Send> {
    let act = act.clone();
    Box::new(move |_| {
        let act = act.clone();
        with_session(move |session| act(session));
    })
}

fn without_access_key(label: &str) -> String {
    label.replace('_', "__")
}
