use std::fmt::Write;
use std::fs;
use std::rc::Rc;

use adrenaline::playback::equalizer::{
    Band, Curve, Equalization, HIGHEST_FREQUENCY, LARGEST_GAIN, LOWEST_FREQUENCY, Preset, Shape,
    WIDTHS, frequency_at, position_of, presets, text_format,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::dialogs::{self, Kind};
use crate::menus::{Action, Subject, line};
use crate::session::Session;
use crate::{App, BandNode, Equalizer};

const PRESET_FILES: Kind = Kind {
    name: "Preset",
    extensions: &["txt"],
};
const REACH: f32 = 18.0;
const SNAP_TO_ZERO_DB: f32 = 0.3;
const PIXELS_PER_POINT: usize = 3;
const FREQUENCY_STEP: f32 = 1.059_463;
const GAIN_STEP_DB: f32 = 0.5;
const WIDTH_STEP: f32 = 1.15;
const SHAPES: [Shape; 3] = [Shape::LowShelf, Shape::Bell, Shape::HighShelf];

impl Session {
    pub fn connect_equalizer(self: &Rc<Self>, app: &App) {
        let page = app.global::<Equalizer>();
        let session = self.clone();
        page.on_resized(move |width, height| {
            session.graph_size.set((width as f32, height as f32));
            session.show_equalizer();
        });
        page.on_toggle(self.on(|session| {
            session.change_settings(|settings| {
                settings.equalizer.enabled = !settings.equalizer.enabled;
            });
            session.show_equalizer();
        }));
        let session = self.clone();
        page.on_nearest(move |x, y| session.nearest_band(x, y).map_or(-1, |band| band as i32));
        let session = self.clone();
        page.on_place(move |band, x, y| {
            session.change_band(band as usize, |band| {
                band.frequency = frequency_at(x);
                band.gain_db = snapped(gain_at(y));
            });
        });
        page.on_add(self.on_point(|session, x, y| {
            session.change_curve(|curve| {
                curve
                    .bands
                    .push(Band::bell(frequency_at(x), snapped(gain_at(y))));
            });
            session.select_band(session.settings.borrow().equalizer.curve.bands.len() as i32 - 1);
        }));
        page.on_remove(self.on_row(|session, band| {
            session.change_curve(|curve| {
                if band < curve.bands.len() {
                    curve.bands.remove(band);
                }
            });
            session.select_band(band.saturating_sub(1) as i32);
        }));
        let step = |change: fn(&mut Band, f32)| {
            let session = self.clone();
            move |by: i32| session.change_selected_band(|band| change(band, by as f32))
        };
        page.on_step_frequency(step(|band, by| {
            band.frequency = (band.frequency * FREQUENCY_STEP.powf(by))
                .round()
                .clamp(LOWEST_FREQUENCY, HIGHEST_FREQUENCY);
        }));
        page.on_step_gain(step(|band, by| {
            let steps = (band.gain_db / GAIN_STEP_DB).round() + by;
            band.gain_db = (steps * GAIN_STEP_DB).clamp(-LARGEST_GAIN, LARGEST_GAIN);
        }));
        page.on_step_width(step(|band, by| {
            band.q = (band.q / WIDTH_STEP.powf(by)).clamp(*WIDTHS.start(), *WIDTHS.end());
        }));
        page.on_set_shape(self.on_value(|session, shape| {
            session.change_selected_band(|band| band.shape = SHAPES[shape as usize]);
        }));
        page.on_set_preamp(self.on_value(|session, decibels| {
            session.change_curve(|curve| curve.preamp_db = snapped(decibels));
        }));
        page.on_make_room(self.on(|session| {
            session.change_curve(|curve| *curve = std::mem::take(curve).without_clipping());
        }));
        page.on_choose_preset(self.on_point(Self::open_preset_menu));
        page.on_save_preset(self.on_text(|session, name| session.save_preset(name.trim())));
        page.on_delete_preset(self.on(|session| {
            session.ask(
                "Delete this preset?",
                "The sound stays as it is now, but the preset cannot be brought back.",
                "Delete",
                Self::delete_preset,
            );
        }));
        page.on_import(self.on(|_| import_preset()));
        page.on_export(self.on(Self::export_preset));
    }

    fn delete_preset(&self) {
        self.change_equalization(|equalizer| {
            let curve = equalizer.curve.clone();
            equalizer.presets.retain(|preset| preset.curve != curve);
        });
    }

    pub fn use_preset(&self, row: usize) {
        let preset = all_presets(&self.settings.borrow().equalizer).nth(row);
        if let Some(preset) = preset {
            self.change_curve(|curve| *curve = preset.curve);
            self.select_band(0);
        }
    }

    fn change_equalization(&self, change: impl FnOnce(&mut Equalization)) {
        self.change_settings(|settings| change(&mut settings.equalizer));
        self.show_equalizer();
    }

    fn change_curve(&self, change: impl FnOnce(&mut Curve)) {
        self.change_equalization(|equalizer| {
            change(&mut equalizer.curve);
            equalizer.enabled = true;
        });
    }

    fn change_band(&self, band: usize, change: impl FnOnce(&mut Band)) {
        self.change_curve(|curve| {
            if let Some(band) = curve.bands.get_mut(band) {
                change(band);
            }
        });
    }

    fn change_selected_band(&self, change: impl FnOnce(&mut Band)) {
        if let Some(app) = self.app.upgrade()
            && let Ok(band) = usize::try_from(app.global::<Equalizer>().get_selected())
        {
            self.change_band(band, change);
        }
    }

    fn select_band(&self, band: i32) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Equalizer>().set_selected(band);
        }
    }

    fn nearest_band(&self, x: f32, y: f32) -> Option<usize> {
        let (width, height) = self.graph_size.get();
        let distance = |band: &Band| {
            let across = (position_of(band.frequency) - x) * width;
            let down = (place_of(band.gain_db) - y) * height;
            across.hypot(down)
        };
        let settings = self.settings.borrow();
        let bands = settings.equalizer.curve.bands.iter().map(distance);
        bands
            .enumerate()
            .filter(|(_, distance)| *distance < REACH)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(band, _)| band)
    }

    pub fn show_equalizer(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<Equalizer>();
        let settings = self.settings.borrow();
        let equalizer = &settings.equalizer;
        let (line, area) = drawn(&equalizer.curve, self.graph_size.get());
        page.set_enabled(equalizer.enabled);
        page.set_line(line.into());
        page.set_area(area.into());
        page.set_bands(ModelRc::new(VecModel::from_iter(
            equalizer.curve.bands.iter().map(node),
        )));
        page.set_preamp(equalizer.curve.preamp_db);
        page.set_preamp_shown(decibels(equalizer.curve.preamp_db).into());
        let is_current = |preset: &Preset| preset.curve == equalizer.curve;
        let current = all_presets(equalizer).find(is_current);
        page.set_unsaved(current.is_none());
        page.set_own_preset(equalizer.presets.iter().any(is_current));
        page.set_preset(current.map_or("Custom".into(), |preset| preset.name.into()));
    }

    fn open_preset_menu(&self, x: f32, y: f32) {
        let settings = self.settings.borrow();
        let equalizer = &settings.equalizer;
        let first_own = presets::built_in().count();
        let lines = all_presets(equalizer)
            .enumerate()
            .map(|(row, preset)| {
                line(&preset.name, Action::UsePreset(row))
                    .chosen_if(preset.curve == equalizer.curve)
                    .separated_if(row == first_own)
            })
            .collect();
        drop(settings);
        self.open_menu(lines, Subject::default(), (x, y));
    }

    fn save_preset(&self, name: &str) {
        if name.is_empty() {
            return;
        }
        self.change_equalization(|equalizer| {
            let preset = Preset {
                name: name.into(),
                curve: equalizer.curve.clone(),
            };
            equalizer.presets.retain(|known| known.name != name);
            equalizer.presets.push(preset);
        });
    }

    fn export_preset(&self) {
        let settings = self.settings.borrow();
        let equalizer = &settings.equalizer;
        let current = all_presets(equalizer).find(|preset| preset.curve == equalizer.curve);
        let name = current.map_or("Equalizer".into(), |preset| preset.name);
        let text = text_format::write(&equalizer.curve);
        dialogs::save_file(
            "Export equalizer preset",
            &PRESET_FILES,
            &format!("{name}.txt"),
            move |file| fs::write(file, text),
        );
    }

    fn add_imported_preset(&self, name: &str, text: &str) {
        let Some(parsed) = text_format::parse(text) else {
            self.notify(&format!("{name} is not an equalizer preset"));
            return;
        };
        self.change_curve(|curve| *curve = parsed.curve);
        self.select_band(0);
        self.save_preset(name);
        if parsed.ignored > 0 {
            self.notify(&format!(
                "Imported {name}. Filters left out because they are not supported: {}",
                parsed.ignored
            ));
        }
    }
}

fn import_preset() {
    dialogs::read_file(
        "Import an Equalizer APO or AutoEq preset",
        &PRESET_FILES,
        |file| fs::read_to_string(file),
        |session, name, text| {
            session.add_imported_preset(name.trim_end_matches(" ParametricEQ"), &text);
        },
    );
}

fn all_presets(equalizer: &Equalization) -> impl Iterator<Item = Preset> + '_ {
    presets::built_in().chain(equalizer.presets.iter().cloned())
}

fn gain_at(place: f32) -> f32 {
    (0.5 - place.clamp(0.0, 1.0)) * 2.0 * LARGEST_GAIN
}

fn place_of(gain_db: f32) -> f32 {
    0.5 - gain_db.clamp(-LARGEST_GAIN, LARGEST_GAIN) / (2.0 * LARGEST_GAIN)
}

fn snapped(gain_db: f32) -> f32 {
    if gain_db.abs() < SNAP_TO_ZERO_DB {
        0.0
    } else {
        (gain_db * 10.0).round() / 10.0
    }
}

fn node(band: &Band) -> BandNode {
    BandNode {
        x: position_of(band.frequency),
        y: place_of(band.gain_db),
        frequency: match band.frequency {
            1_000.0.. => format!("{:.2} kHz", band.frequency / 1_000.0),
            _ => format!("{:.0} Hz", band.frequency),
        }
        .into(),
        gain: decibels(band.gain_db).into(),
        width: format!("Q {:.2}", band.q).into(),
        shape: SHAPES
            .iter()
            .position(|shape| *shape == band.shape)
            .unwrap_or_default() as i32,
    }
}

pub fn decibels(gain: f32) -> String {
    let sign = if gain > 0.0 { "+" } else { "" };
    format!("{sign}{gain:.1} dB")
}

fn drawn(curve: &Curve, (width, height): (f32, f32)) -> (String, String) {
    let last = width.max(1.0) as usize;
    let columns = (0..last).step_by(PIXELS_PER_POINT).chain([last]);
    let frequencies = columns
        .clone()
        .map(|column| frequency_at(column as f32 / last as f32));
    let mut points = String::new();
    for (column, gain) in columns.zip(curve.response(frequencies)) {
        let _ = write!(points, "L{column},{:.1}", place_of(gain) * height);
    }
    let middle = height / 2.0;
    let line = format!("M{}", &points[1..]);
    (line, format!("M0,{middle}{points}L{last},{middle}Z"))
}
