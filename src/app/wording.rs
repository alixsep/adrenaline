use adrenaline::clock::{DAY, HOUR, MINUTE, seconds_now};
use adrenaline::library::groups::Group;

pub fn song_count(count: usize) -> String {
    counted(count, "song")
}

pub fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        _ => format!("{count} {what}s"),
    }
}

pub fn artist_or_count(group: &Group) -> String {
    match group.artist.as_str() {
        "" => song_count(group.tracks.len()),
        artist => artist.to_owned(),
    }
}

pub fn time_since(moment: i64) -> String {
    let (count, unit) = match seconds_now() - moment {
        ..MINUTE => return "Just now".into(),
        elapsed @ ..HOUR => (elapsed / MINUTE, "minute"),
        elapsed @ ..DAY => (elapsed / HOUR, "hour"),
        elapsed => (elapsed / DAY, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

pub fn file_size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.0;
    match megabytes < 1_000.0 {
        true => format!("{megabytes:.1} MB"),
        false => format!("{:.1} GB", megabytes / 1_000.0),
    }
}
