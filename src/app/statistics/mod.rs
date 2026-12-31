pub mod leader_model;

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use adrenaline::clock::seconds_now;
use adrenaline::domain::listen::Listen;
use adrenaline::library::groups::Group;
use adrenaline::statistics::{Collection, Listening, Period, Step, Tally, Totals};
use chrono::NaiveDate;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::browsing::song_model::clock;
use crate::covers::Covers;
use crate::errors::report;
use crate::player::up_next::ids_of;
use crate::preferences::play_needed;
use crate::session::{Session, with_session};
use crate::statistics::leader_model::{Entry, LeaderModel};
use crate::wording::{artist_or_count, song_count};
use crate::{App, Figure, Leader, Page, ShareOfSongs, Shell, Statistics, StatisticsBar};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
/// Heights a chart may reach, chosen so that half of them is easy to read too.
const ROUND_TIMES: [u64; 13] = [
    2 * MINUTE,
    10 * MINUTE,
    30 * MINUTE,
    HOUR,
    2 * HOUR,
    4 * HOUR,
    6 * HOUR,
    8 * HOUR,
    12 * HOUR,
    16 * HOUR,
    24 * HOUR,
    36 * HOUR,
    48 * HOUR,
];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const LONG_WEEKDAYS: [&str; 7] = [
    "Mondays",
    "Tuesdays",
    "Wednesdays",
    "Thursdays",
    "Fridays",
    "Saturdays",
    "Sundays",
];

pub struct StatisticsView {
    songs: Rc<LeaderModel>,
    artists: Rc<LeaderModel>,
    albums: Rc<LeaderModel>,
    genres: Rc<LeaderModel>,
}

impl StatisticsView {
    pub fn new(covers: &Rc<Covers>) -> Self {
        let model = || Rc::new(LeaderModel::new(covers.clone()));
        Self {
            songs: model(),
            artists: model(),
            albums: model(),
            genres: model(),
        }
    }

    pub fn cover_loaded(&self, path: &Path) {
        for model in [&self.songs, &self.artists, &self.albums, &self.genres] {
            model.cover_loaded(path);
        }
    }
}

impl Session {
    pub fn connect_statistics(self: &Rc<Self>, app: &App) {
        let page = app.global::<Statistics>();
        page.set_weekdays(rows(WEEKDAYS.map(Into::into)));
        page.set_songs(ModelRc::from(self.statistics.songs.clone()));
        page.set_artists(ModelRc::from(self.statistics.artists.clone()));
        page.set_albums(ModelRc::from(self.statistics.albums.clone()));
        page.set_genres(ModelRc::from(self.statistics.genres.clone()));
        page.on_opened(self.on(Self::refresh_statistics));
        page.on_choose_period(self.on_value(|session, period| {
            if let Some(app) = session.app.upgrade() {
                app.global::<Statistics>().set_period(period);
            }
            session.refresh_statistics();
        }));
        page.on_play_song(self.on_row(|session, row| {
            let songs = ids_of(&session.statistics.songs.songs());
            session.control(|player| player.play_all(&songs, Some(row)));
        }));
        let show = |models: fn(&StatisticsView) -> &Rc<LeaderModel>, page| {
            self.on_row(move |session, row| {
                if let Some(id) = models(&session.statistics).group_at(row) {
                    session.show_group(page, |group| group.id == id);
                }
            })
        };
        page.on_open_artist(show(|view| &view.artists, Page::Artists));
        page.on_open_album(show(|view| &view.albums, Page::Albums));
        page.on_open_genre(show(|view| &view.genres, Page::Genres));
    }

    pub fn refresh_statistics(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        if app.global::<Shell>().get_page() != Page::Statistics {
            return;
        }
        let chosen = app.global::<Statistics>().get_period();
        let period = Period::ALL[chosen.clamp(0, 3) as usize];
        let (catalog, library) = (self.catalog(), self.library());
        let current = self.player.borrow().current_listen(false);
        std::thread::spawn(move || {
            let store = library.store();
            let recorded = report("listens", store.and_then(|store| store.listens(i64::MIN)));
            let listens: Vec<Listen> = recorded.into_iter().flatten().chain(current).collect();
            let now = seconds_now();
            let listening = Listening::of(&catalog, &listens, period, now);
            let collection = Collection::of(&catalog, now);
            with_session(move |session| session.show_statistics(period, listening, &collection));
        });
    }

    fn show_statistics(&self, period: Period, listening: Listening, collection: &Collection) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<Statistics>();
        if Period::ALL[page.get_period().clamp(0, 3) as usize] != period {
            return;
        }
        let needed = play_needed(&self.settings.borrow().plays);
        let history = history(&listening, period);
        page.set_since(format!("{history}. A song counts as played after {needed}.").into());
        page.set_figures(rows(figures(&listening)));
        show_timeline(&page, &listening);
        show_hours(&page, &listening.week);
        show_collection(&page, collection);

        let most = |tally: Option<&Tally>| tally.map_or(1, |tally| tally.plays) as f32;
        let highest = most(listening.songs.first().map(|(_, tally)| tally));
        let songs = listening.songs.into_iter().map(|(song, tally)| Entry {
            leader: Leader {
                title: song.tags.title.as_str().into(),
                subtitle: song.tags.artists.join(", ").into(),
                ..leader(tally, highest)
            },
            song,
            group: None,
        });
        self.statistics.songs.show(songs.collect());
        let show_groups = |model: &LeaderModel, groups: Vec<(Group, Tally)>| {
            let highest = most(groups.first().map(|(_, tally)| tally));
            let entries = groups.into_iter().filter_map(|(group, tally)| {
                Some(Entry {
                    leader: Leader {
                        subtitle: artist_or_count(&group).into(),
                        title: group.title.into(),
                        ..leader(tally, highest)
                    },
                    song: group.tracks.into_iter().next()?,
                    group: Some(group.id),
                })
            });
            model.show(entries.collect());
        };
        show_groups(&self.statistics.artists, listening.artists);
        show_groups(&self.statistics.albums, listening.albums);
        show_groups(&self.statistics.genres, listening.genres);
    }
}

fn history(listening: &Listening, period: Period) -> String {
    let Some(since) = listening.since else {
        return "Every song you play from now on is counted here".into();
    };
    let since = since.format("%-d %B %Y");
    match listening.undated {
        plays if plays > 0 && period == Period::All => {
            format!("Since {since}, and {} without a date", play_count(plays))
        }
        _ => format!("Since {since}"),
    }
}

fn leader(tally: Tally, highest: f32) -> Leader {
    Leader {
        plays: play_count(tally.plays).into(),
        time: time(tally.listened).into(),
        level: tally.plays as f32 / highest,
        ..Leader::default()
    }
}

fn figures(listening: &Listening) -> [Figure; 6] {
    let Listening {
        totals,
        before,
        streak,
        ..
    } = listening;
    let compared = |of: fn(&Totals) -> f64| match before.as_ref().map(of) {
        Some(before) if before > 0.0 => {
            let change = (of(totals) / before - 1.0) * 100.0;
            match change.round() {
                0.0 => "Same as before".into(),
                change if change > 0.0 => format!("{change}% more than before"),
                change => format!("{}% less than before", -change),
            }
        }
        _ => String::new(),
    };
    let heard = totals.plays + totals.skips;
    let skipped = match heard {
        0 => 0.0,
        _ => f64::from(totals.skips) * 100.0 / f64::from(heard),
    };
    [
        figure(
            "Listened",
            time(totals.listened),
            compared(|totals| totals.listened.as_secs_f64()),
        ),
        figure(
            "Plays",
            thousands(totals.plays as usize),
            compared(|totals| totals.plays.into()),
        ),
        figure(
            "Different songs",
            thousands(totals.songs),
            compared(|totals| totals.songs as f64),
        ),
        figure(
            "Heard for the first time",
            thousands(totals.discoveries),
            String::new(),
        ),
        figure(
            "Skipped",
            format!("{skipped:.0}%"),
            match totals.skips {
                1 => "1 time".into(),
                skips => format!("{} times", thousands(skips as usize)),
            },
        ),
        figure(
            "Days in a row",
            thousands(streak.current),
            format!("Longest {}", thousands(streak.longest)),
        ),
    ]
}

fn show_timeline(page: &Statistics, listening: &Listening) {
    let timeline = &listening.timeline;
    let longest = timeline.iter().max_by_key(|(_, tally)| tally.listened);
    let longest = longest.filter(|(_, tally)| !tally.listened.is_zero());
    let top = round_time(longest.map_or(Duration::ZERO, |(_, tally)| tally.listened));
    let name = |start| step_name(start, listening.step);
    let labels_apart = timeline.len().div_ceil(12);
    let bars = timeline
        .iter()
        .enumerate()
        .map(|(index, (start, tally))| StatisticsBar {
            label: match (timeline.len() - 1 - index).is_multiple_of(labels_apart) {
                true => step_label(*start, listening.step, timeline.len()).into(),
                false => "".into(),
            },
            level: tally.listened.div_duration_f32(top),
            note: format!(
                "{}: {}, {}",
                name(*start),
                time(tally.listened),
                play_count(tally.plays)
            )
            .into(),
        });
    page.set_timeline(rows(bars));
    page.set_top(time(top).into());
    page.set_middle(time(top / 2).into());
    page.set_busiest(match longest {
        Some((start, tally)) => format!("Most: {}, {}", name(*start), time(tally.listened)).into(),
        None => "Nothing played yet".into(),
    });
}

fn show_hours(page: &Statistics, week: &[[Duration; 24]; 7]) {
    let cells = || week.iter().flatten().enumerate();
    let longest = cells().max_by_key(|(_, listened)| **listened);
    let longest = longest.filter(|(_, listened)| !listened.is_zero());
    let name = |cell: usize| format!("{} at {}:00", LONG_WEEKDAYS[cell / 24], cell % 24);
    let hours = cells().map(|(cell, listened)| StatisticsBar {
        label: "".into(),
        level: longest.map_or(0.0, |(_, most)| listened.div_duration_f32(*most)),
        note: format!("{}: {}", name(cell), time(*listened)).into(),
    });
    page.set_hours(rows(hours));
    page.set_busiest_hour(match longest {
        Some((cell, _)) => format!("Most: {}", name(cell)).into(),
        None => "".into(),
    });
}

fn show_collection(page: &Statistics, collection: &Collection) {
    let average = collection.length / collection.songs.max(1) as u32;
    let played = collection.songs - collection.unplayed;
    let heard = match collection.songs {
        0 => 0,
        songs => played * 100 / songs,
    };
    page.set_collection(rows([
        figure("Songs", thousands(collection.songs), String::new()),
        figure("Albums", thousands(collection.albums), String::new()),
        figure("Artists", thousands(collection.artists), String::new()),
        figure(
            "Length",
            time(collection.length),
            format!("{} on average", clock(average)),
        ),
        figure("Size", size(collection.size), String::new()),
        figure(
            "Played",
            format!("{heard}%"),
            match collection.unplayed {
                0 => String::new(),
                unplayed => format!("{} never played", song_count(unplayed)),
            },
        ),
    ]));

    let added = collection.growth.iter().map(|(_, count)| *count);
    let top = added.clone().max().unwrap_or_default().next_multiple_of(2);
    let bars = collection
        .growth
        .iter()
        .map(|(month, count)| StatisticsBar {
            label: month.format("%b").to_string().into(),
            level: *count as f32 / top.max(1) as f32,
            note: format!("{}: {}", month.format("%B %Y"), song_count(*count)).into(),
        });
    page.set_has_growth(top > 0);
    page.set_growth(rows(bars));
    page.set_growth_top(thousands(top).into());
    page.set_growth_middle(thousands(top / 2).into());
    page.set_growth_note(format!("{} in the last twelve months", song_count(added.sum())).into());

    page.set_decades(shares(&collection.decades));
    page.set_formats(shares(&collection.formats));
    page.set_qualities(shares(&collection.qualities));
}

fn shares(counts: &[(String, usize)]) -> ModelRc<ShareOfSongs> {
    let most = counts.iter().map(|(_, count)| *count).max().unwrap_or(1);
    rows(counts.iter().map(|(label, count)| ShareOfSongs {
        label: label.as_str().into(),
        level: *count as f32 / most as f32,
        count: thousands(*count).into(),
    }))
}

fn figure(label: &str, value: String, note: String) -> Figure {
    Figure {
        label: label.into(),
        value: value.into(),
        note: note.into(),
    }
}

fn rows<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

fn step_name(start: NaiveDate, step: Step) -> String {
    match step {
        Step::Day => start.format("%A %-d %B").to_string(),
        Step::Month => start.format("%B %Y").to_string(),
        Step::Year => start.format("%Y").to_string(),
    }
}

fn step_label(start: NaiveDate, step: Step, steps: usize) -> String {
    let format = match step {
        Step::Day if steps <= 7 => "%a",
        Step::Day => "%-d %b",
        Step::Month if steps <= 12 => "%b",
        Step::Month => "%b %y",
        Step::Year => "%Y",
    };
    start.format(format).to_string()
}

fn round_time(longest: Duration) -> Duration {
    let seconds = longest.as_secs();
    let round = ROUND_TIMES.into_iter().find(|round| *round >= seconds);
    Duration::from_secs(round.unwrap_or_else(|| seconds.next_multiple_of(48 * HOUR)))
}

fn time(duration: Duration) -> String {
    let (hours, minutes) = (duration.as_secs() / HOUR, duration.as_secs() / MINUTE % 60);
    match (hours, minutes) {
        (0, 0) if !duration.is_zero() => format!("{} s", duration.as_secs()),
        (0, _) => format!("{minutes} min"),
        (100.., _) | (_, 0) => format!("{} h", thousands(hours as usize)),
        _ => format!("{hours} h {minutes} min"),
    }
}

fn play_count(plays: u32) -> String {
    match plays {
        1 => "1 play".into(),
        _ => format!("{} plays", thousands(plays as usize)),
    }
}

fn thousands(number: usize) -> String {
    match number {
        0..1_000 => number.to_string(),
        _ => format!("{},{:03}", thousands(number / 1_000), number % 1_000),
    }
}

fn size(bytes: u64) -> String {
    let gigabytes = bytes as f64 / 1e9;
    match gigabytes {
        ..1.0 => format!("{:.0} MB", bytes as f64 / 1e6),
        _ => format!("{gigabytes:.1} GB"),
    }
}
