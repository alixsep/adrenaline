import type { IconName } from "../widgets/Icon";
import type { Song } from "../player/songs";
import { searchFor } from "../demo/state/search";

export interface Playlist {
  name: string;
  icon: IconName;
  holds: (song: Song) => boolean;
}

export function listOf(name: string, titles: readonly string[], icon: IconName = "playlist"): Playlist {
  return { name, icon, holds: ({ title }) => titles.includes(title) };
}

/** A search that was kept fills itself. */
export function smart(name: string, search: string, icon: IconName = "smart"): Playlist {
  return { name, icon, holds: searchFor(search) };
}

export const builtIn: readonly Playlist[] = [
  listOf("For right now", ["Utmost Savage Mode, Pt.2", "P.A.T.", "The Ringer", "New Gods", "The Streets"], "now"),
  smart("On repeat", "plays:>60", "repeat"),
  listOf("Recently added", ["Dance No More", "BASS DOWN LOW"], "recent"),
  listOf("Rediscover", ["Rice Balls"], "rediscover"),
  smart("Most played", "plays:>0", "most-played"),
  smart("Never played", "plays:0", "never-played"),
];
export const ALWAYS_SHOWN = 3;

export const ownAtFirst: readonly Playlist[] = [
  listOf("Gym", ["Utmost Savage Mode, Pt.2", "P.A.T.", "BASS DOWN LOW"]),
  smart("House", "genre:house"),
  smart("This decade", "year:>2019"),
];
