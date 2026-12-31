# Contributing

Bugs and ideas are welcome as [issues](https://github.com/alixsep/adrenaline/issues). For anything larger than a fix, please
open one before you write code, so that the work fits where Adrenaline is going.

## Checks

`./check.sh` checks the formatting, runs Clippy and runs every test. It has to pass, and GitHub runs the same script.

On Debian and Ubuntu it needs
`clang cmake g++ libasound2-dev libclang-dev libfontconfig-dev pkg-config`, on Fedora
`alsa-lib-devel clang-devel cmake fontconfig-devel gcc-c++`. Rust installs the right version of itself from
`rust-toolchain.toml`.

Keep code small and readable, so that it explains itself. A comment says why, and only where the code cannot. Tests cover
what is risky: files, the library and playback.

`benchmarks/run.sh` measures how fast Adrenaline opens and closes and what it uses, beside other players if you name them. It
needs Podman and Fedora with KWin, and works on copies of the players' home folders. Leave the computer alone until it is done.

## Layout

- `src/lib`: the core, a package of its own (`adrenaline-core`) without anything from the interface, so that other programs can use it. `LibraryFolder::read` opens a library for them without ever writing to it
- `src/lib/domain`: tracks, listens, the play queue and how names compare, free of I/O
- `src/lib/library`: the SQLite store, folder scanning, tags, artwork, and the journal through which every song file is changed and undone
- `src/lib/playback`: decoding, mixing, output, equalizer, loudness
- `src/lib/editing`: the editor's drafts, tools, name patterns and online lookup
- `src/lib/checkup`: naming rules, checks, suggested fixes and the inbox
- `src/lib/lyrics`: timed and plain lyrics from tags, `.lrc` files and LRCLIB
- `src/lib/playlists`: playlist contents and M3U files
- `src/app`: the program. `session` owns the shared state; each area (`browsing`, `player`, `editor`, `checkup`, `inbox`, `library`, `statistics`, …) has its own folder or module and its own global in the Slint files. `task` is for work in the background and `dialogs` for choosing files
- `src/app/ui`: the Slint files, a crate of their own so that they are only compiled when they change
- `src/app/linux`, `src/app/windows`: the tray, notifications, media controls, updating and start-up of each system behind the same functions, used as `system`
- `assets`: bundled fonts (Sofia Sans, OFL) and the licence of the icons (Phosphor, MIT)
- `site`: the landing page (React, TypeScript, Vite), with a small working copy of the app. GitHub publishes it from `main`

## The landing page

In `site`, `npm ci` and `npm run dev` show it, and `npm test` builds it and tries it in Chrome.

- `src/page`: the parts of the page and their words. `Features.tsx` has their order
- `src/content`: everything made up or measured, such as songs, problems, statistics and benchmarks
- `src/demo`: the copy of the app, divided into its window, player and pages. `src/widgets` are the controls they share
- `src/player`, `src/dither`: a player without sound, and the texture
- `src/from-app`: icons, colours and sizes, taken from the app's own files on every build and never edited

`tests/app.test.ts` fails when the app and the page no longer call something the same, and names it. Words that the app uses in many places are only missed once all of them are gone.

## How music is kept

One flat folder, named `Artist - Title`, without subfolders: what belongs together comes from the tags. New songs wait in
the inbox until they are added. Nothing changes without being asked. Every change to a song file goes through `Journal`,
which makes it possible to undo it.

## Interface rules

- Panels are square, touch each other and the window's edge, and differ only in tone. Dialogs and
  notices float above them with `surface-radius`, and controls use `control-radius`. Menus are square: their highlight
  fills the row from edge to edge and never glides.
- Content starts one `inset` from the panel's edge.
- Without a song colour the interface is bone and ink. The dithered texture on the deck is the decoration; it moves with
  the music, never reacts to the pointer, slows to a drift when nothing plays, and then stops while another window is in
  use. New colours come in dot by dot.
- Controls are `control` high and share a centre line. The fonts' line metrics are set so capitals sit exactly in the
  middle of a line, which centres text against icons.
- A `quiet` button is bare: only its words and icon brighten under the pointer. A background marks what is selected or
  what looks like a button at rest.
- Window buttons sit in the top right corner, in the mini player too. The volume lies under them in the same column.
- A name too long for its line rolls by. The song's title, artist and album never end in dots on the player.
- Every page opens the way it was left: position, open album, order and search. The first time it opens at the current
  song, which stays current after it ends. While its row is out of view, a button leads back to it, as do its title on
  the deck and Ctrl+J. All lists come from `scrolling.slint`, which keeps their places.
- What opens moves from its place to its place, with everything in it from the first frame on.
- Whatever is lost for good, or changes files from out of sight, asks first through `Session::ask`. The button repeats what
  happens, such as "Delete", and Escape is always a no. What a click brings back does not ask.
- Three words, three places: "Undo" takes back a change to files, on its own page. "Ignore" silences a problem in Checkup,
  and "Ignored" lists those. Neither is ever called history.
- A control without words names itself, with its shortcut, when the pointer rests on it for half a second. Its neighbours
  then answer at once, and a click, key or scroll sends the hint away. `IconButton` does this with its label, anything else
  uses `HintArea`. Only the play triangle on a cover stays silent.

## Waiting for Slint

- Glides: Slint had the same jump reported as https://github.com/slint-ui/slint/issues/15482. Once a release has
  https://github.com/slint-ui/slint/pull/15680, `touchpad.rs` only needs to make swipes longer (`REACH`), if it can still
  hand them to Slint with their phases. That release also adds up the speed of repeated flicks.
- `vendor/i-slint-renderer-software` can go once a release has both changes named in `Cargo.toml`.

## Updating

Every copy asks GitHub for the latest release. `Installation` finds out how the copy came onto the computer, downloads the
same kind and puts it in place. A download only counts if its checksum is the one GitHub states, and only takes over once
it has started with `--version`. The names of the downloads are part of this, so they cannot change between releases.

To try it without a release, set `ADRENALINE_RELEASES` while building to the address of a file in the form of GitHub's
answer.

## Releases

1. Change `version` in `Cargo.toml`, run `cargo check`, and add the version to
   `packaging/linux/io.github.alixsep.adrenaline.metainfo.xml`.
2. Push a tag with the same number, such as `v1.0.0`.
3. GitHub builds every download, installs and starts it on each system, and prepares a draft. Read it and publish it. From then on every copy offers it
   to its user.

`packaging/release.sh linux` and `packaging/release.sh windows` build the same downloads on your own computer. They need
Podman or Docker, and nothing else. The Release workflow can also be started by hand, which builds and tries everything
without releasing it.
