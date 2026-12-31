<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/hero-still.webp">
    <img src="docs/hero.webp" alt="Adrenaline" width="100%">
  </picture>
</p>

<p align="center">
  <strong>Rust-based native music player for Linux and Windows that keeps your collection in order.</strong>
</p>

<p align="center">
  <a href="https://github.com/alixsep/adrenaline/releases/latest"><img src="https://img.shields.io/badge/Windows-10_and_11-d9d5cc?style=for-the-badge&labelColor=232329" alt="Download for Windows 10 and 11"></a>
  <a href="https://github.com/alixsep/adrenaline/releases/latest"><img src="https://img.shields.io/badge/Linux-x64_and_ARM-d9d5cc?style=for-the-badge&labelColor=232329" alt="Download for Linux, for Intel, AMD and ARM"></a>
  <a href="https://alixsep.github.io/adrenaline/"><img src="https://img.shields.io/badge/Try_it_in_your_browser-d9d5cc?style=for-the-badge" alt="Try it in your browser"></a>
</p>

<p align="center">
  <a href="https://github.com/alixsep/adrenaline/releases"><img src="https://img.shields.io/github/v/release/alixsep/adrenaline?style=flat-square&labelColor=232329&label=version&color=3a3a42" alt="Latest version"></a>
  <a href="https://github.com/alixsep/adrenaline/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/alixsep/adrenaline/ci.yml?style=flat-square&labelColor=232329&branch=main&label=checks" alt="Checks"></a>
  <a href="https://github.com/alixsep/adrenaline/releases"><img src="https://img.shields.io/github/downloads/alixsep/adrenaline/total?style=flat-square&labelColor=232329&color=3a3a42" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-AGPL--3.0-3a3a42?style=flat-square&labelColor=232329" alt="Licence: AGPL-3.0"></a>
  <a href="https://alixsep.com"><img src="https://img.shields.io/badge/support-Alixsep-3a3a42?style=flat-square&labelColor=232329" alt="Support Alixsep"></a>
</p>

![Adrenaline with an open album, the playing song above it and what comes up next beside it](docs/album.webp)

For people who keep their music as files. It opens in a moment, stays light with thousands of songs, and never changes a
file without being asked.

## Download

Everything is on the [releases page](https://github.com/alixsep/adrenaline/releases/latest), for Intel, AMD and ARM.

| Your system | Download |
|---|---|
| Windows 10 and 11 | `setup.exe`, or `portable.zip` to run it from any folder |
| Debian, Ubuntu, Mint | `.deb` |
| Fedora, openSUSE | `.rpm` |
| Arch, Manjaro | `.pkg.tar.zst` |
| Any other Linux from 2022 or later | `.AppImage`, or `.tar.gz` |

Adrenaline tells you when there is a new version, and installs it when you say so.

Windows may warn about an unknown publisher, because the program is not signed. Choose "More info", then "Run anyway".

## What it does

### Keeps order

Checkup finds missing details, duplicates, wrong covers and names spelled in two ways, and offers a fix for each. New songs
wait in the Inbox until they are right. Every tag of one or many songs can be edited. Every change to a file can be undone
for 30 days, or for as long as you choose, and a deleted song can be brought back.

![Checkup, with what it found](docs/checkup.webp)

### Finds and remembers

Browse by song, album, artist, genre and folder. Search with filters such as `genre:rock year:>2015 plays:0`, and keep any
search as a smart playlist. Statistics show what you listened to and when, and ListenBrainz can keep your history if you
connect it.

![Statistics of a month](docs/statistics.webp)

### Plays

MP3, FLAC, AAC, ALAC, Vorbis, Opus, WAV and AIFF without gaps, with crossfade, ReplayGain and a parametric equalizer that
reads AutoEq presets. Slowed + reverb and nightcore are one click away, with speed, pitch and reverb to set by hand.

![New Gods by Grimes, slowed, with every setting of the effects open](docs/effects.webp)

Lyrics follow the song, and a click on a line jumps to it.

![The lyrics of Utmost Savage Mode, Pt.2 by Alixsep, at the line that is sung](docs/lyrics.webp)

### Takes any shape

The mini player is a bar, a strip, a tile or a tower, whatever you drag it to. The colour comes from the song, or from you.

![The mini player in different shapes](docs/mini-players.webp)

It also has media keys, a tray icon, a timer to stop playing, and support for screen readers.

<details>
<summary>More pictures</summary>

![An album, open between the others](docs/open-album.webp)

![The large player, which fills the window with the cover](docs/large.webp)

![The equalizer, with a curve drawn by hand](docs/equalizer.webp)

![Settings for the appearance](docs/appearance.webp)

</details>

## Light

Measured beside two other players that run on Linux, each with the same 4,049 songs. Less is better everywhere.

![Bars that compare how fast the three players open and read the songs, and how much memory and processor they use](docs/performance.webp)

<details>
<summary>All numbers, and how they were measured</summary>

| | Adrenaline 1.0.0 | Elisa 26.12.0 | Dopamine 3.0.14 |
|---|--:|--:|--:|
| Opens in | **120 ms** | 728 ms | 453 ms |
| Reads all songs for the first time in | **0.3 s** | 3.3 s | 5.6 s |
| Memory at rest | **66 MB** | 181 MB | 497 MB |
| Memory while playing | **70 MB** | 243 MB | 455 MB |
| Processor at rest, of one core | **0.4%** | 0.6% | 3.7% |
| Processor while minimized, of one core | **0.0%** | **0.0%** | 3.3% |
| Processor while playing, of one core | 4.0% | **3.6%** | 8.8% |
| Installed size | 47 MB | **7 MB**, beside the KDE libraries it shares | 471 MB |

These are medians of 5 rounds on 31 December 2026, in a clean session on an Intel Core i7-12700H with Iris Xe graphics,
Fedora 44 and KWin on Wayland. Memory that programs share is divided between them. The songs were already in the system's
file cache, so the first reading from a slow disk takes longer. [`benchmarks`](benchmarks) has the scripts to repeat it.

</details>

## One library on several computers

Any number of systems and computers can use one library. Under Settings, Library, choose a folder they can all open, on a
shared drive or a NAS, and choose the same folder on each of them. Plays, ratings, playlists and undo are then the same
everywhere. The songs have to be on that drive too.

With Windows and Linux on one computer, turn off Fast Startup in Windows, because it can keep Linux from writing to the
drive.

## Privacy

Adrenaline has no account, no adverts and no tracking. It only goes online for what you ask it to look up, for lyrics if you
switch them on, for ListenBrainz if you connect it, and to ask GitHub for new versions, which you can switch off.

## Build it yourself

With [Rust](https://rustup.rs) and the libraries listed in [CONTRIBUTING.md](CONTRIBUTING.md#checks), this builds Adrenaline
on Linux and adds it to your application menu. `--remove` takes it out again.

```sh
packaging/install.sh
```

With Podman or Docker, `packaging/release.sh linux` or `packaging/release.sh windows` builds every download into
`target/dist` without installing anything else.

## Credits

Made by [Alixsep](https://alixsep.com). Adrenaline is free to use, and if you love it, you can
[support its maker](https://alixsep.com).

It began as a Rust port of [Dopamine](https://github.com/digimezzo/dopamine) by Digimezzo, and its base still follows what
Dopamine does. The interface, name and artwork are its own, and it is not affiliated with Dopamine.

## Licence

Adrenaline is licensed under the [GNU Affero General Public License, version 3](LICENSE). Any part derived from Dopamine's
code stays under Dopamine's licence, the [GNU General Public License, version 3](LICENSE-GPL). Section 13 of both licences
allows the two to be combined.

It is made with [Slint](https://slint.dev) and the [Rubber Band Library](https://breakfastquay.com/rubberband/), both used
under the GNU General Public License. The font is Sofia Sans under the [SIL Open Font License](assets/fonts/OFL.txt), and the
icons are from Phosphor under the [MIT License](assets/PHOSPHOR-LICENSE).
