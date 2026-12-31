use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use adrenaline::library::{scanner, store::Store};
use adrenaline::playback::source::Source;
use rayon::prelude::*;

const OUTPUT_RATE: u32 = 48_000;
const DECODE_SAMPLE: usize = 60;

fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(music), Some(database)) = (arguments.next(), arguments.next()) else {
        anyhow::bail!("usage: library_benchmark <music folder> <new database>");
    };
    let mut store = Store::open(&database)?;
    store.add_folder(&music)?;

    for label in ["first scan", "unchanged scan"] {
        let started = Instant::now();
        let report = scanner::scan(&mut store)?;
        println!("{label}: {:.2?} {report:?}", started.elapsed());
    }

    let started = Instant::now();
    let tracks = store.tracks()?;
    println!("load {} tracks: {:.2?}", tracks.len(), started.elapsed());

    let step = (tracks.len() / DECODE_SAMPLE).max(1);
    let started = Instant::now();
    let audio_seconds: f64 = tracks
        .par_iter()
        .step_by(step)
        .map(|track| {
            let mut samples = Vec::new();
            let outcome =
                Source::open(&track.path, OUTPUT_RATE, Duration::ZERO).and_then(|mut source| {
                    while source.read(&mut samples)? {}
                    Ok(())
                });
            let decoded = samples.len() as f64 / 2.0 / f64::from(OUTPUT_RATE);
            let expected = track.audio.duration.as_secs_f64();
            if outcome.is_err() || (decoded - expected).abs() > 0.5 {
                println!(
                    "{}: {outcome:?}, decoded {decoded:.1}s of {expected:.1}s",
                    track.path.display()
                );
            }
            decoded
        })
        .sum();
    println!(
        "decoded {audio_seconds:.0}s of audio in {:.2?}",
        started.elapsed()
    );
    Ok(())
}
