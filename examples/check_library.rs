use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use adrenaline::checkup::checks::{Checker, Rules, Standards};
use adrenaline::checkup::covers::{CoverChecker, inspect_all, known_covers};
use adrenaline::checkup::disagreements;
use adrenaline::domain::track::Track;
use adrenaline::library::groups::{Grouping, group};
use adrenaline::library::store::Store;

const EXAMPLES_PER_ISSUE: usize = 4;

fn main() -> anyhow::Result<()> {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let show_all = arguments.iter().any(|argument| argument == "--all");
    arguments.retain(|argument| argument != "--all");
    let Some(database) = arguments.first() else {
        anyhow::bail!("usage: check_library [--all] <database>");
    };

    let store = Store::open(Path::new(database))?;
    let tracks: Vec<Arc<Track>> = store.tracks()?.into_iter().map(Arc::new).collect();
    let rules = Rules::new(Standards::default(), Arc::default(), store.approvals()?);

    let started = Instant::now();
    let (mut covers, new) = known_covers(store.covers()?, tracks.iter());
    let inspected = inspect_all(&new);
    store.save_covers(&inspected)?;
    covers.extend(inspected.into_iter().map(|(path, _, cover)| (path, cover)));
    println!(
        "looked at {} covers in {:.1?}",
        new.len(),
        started.elapsed()
    );

    let started = Instant::now();
    let albums = group(Grouping::Album, &tracks);
    let cover_checker = CoverChecker::new(&rules, &albums, &covers);
    let checker = Checker::new(&rules, tracks.iter().map(Arc::as_ref));
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for track in &tracks {
        for issue in checker
            .check(track)
            .into_iter()
            .chain(cover_checker.check(track))
        {
            let description = format!("{issue:?}");
            let kind = description
                .split([' ', '{', '('])
                .next()
                .unwrap_or_default()
                .to_owned();
            found
                .entry(kind)
                .or_default()
                .push(format!("{:?} -> {description}", track.path.file_name()));
        }
    }
    for disagreement in disagreements::find(&tracks, &covers, &rules) {
        found
            .entry(format!("{:?}", disagreement.about))
            .or_default()
            .push(disagreement.description());
    }
    println!(
        "checked {} tracks in {:.1?}",
        tracks.len(),
        started.elapsed()
    );

    let shown = if show_all {
        usize::MAX
    } else {
        EXAMPLES_PER_ISSUE
    };
    for (kind, examples) in found {
        println!("{kind}: {}", examples.len());
        examples
            .iter()
            .take(shown)
            .for_each(|example| println!("    {example}"));
    }
    Ok(())
}
