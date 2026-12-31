import words from "../content/songs/utmost-savage-mode-pt-2.lrc?raw";
import list from "../content/songs/songs.json";

const covers = import.meta.glob<string>("../content/songs/*.webp", { eager: true, import: "default" });

export const songs = list.map(({ levels, name, ...song }) => ({
  ...song,
  cover: covers[`../content/songs/${name}.webp`] ?? "",
  /** How loud each part is, from 0 to 1. */
  levels: Array.from(levels, (level) => Number.parseInt(level, 36) / 35),
}));

export type Song = (typeof songs)[number];

export function songAt(index: number): Song {
  const song = songs[index];
  if (!song) {
    throw new RangeError(`There is no song ${index}`);
  }
  return song;
}

export function indexOf(title: string): number {
  return songs.findIndex((song) => song.title === title);
}

export function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

export interface Line {
  seconds: number;
  words: string;
}

function linesOf(lyrics: string): Line[] {
  return Array.from(lyrics.matchAll(/^\[(\d+):([\d.]+)\](.*)$/gm), ([, minutes, seconds, line = ""]) => ({
    seconds: Number(minutes) * 60 + Number(seconds),
    words: line,
  }));
}

export const lyrics: Partial<Record<string, readonly Line[]>> = { "Utmost Savage Mode, Pt.2": linesOf(words) };
