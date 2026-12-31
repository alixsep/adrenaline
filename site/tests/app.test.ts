import { readdirSync, readFileSync } from "node:fs";

import { expect, test } from "vitest";

import benchmarks from "../src/content/benchmarks.json";
import { REPOSITORY, SUPPORT } from "../src/downloads";
import { effectsOf } from "../src/player/effects";

const ROOT = `${import.meta.dirname}/../..`;

/** What the page calls by the same name as the app. Change both when a test names one of them. */
const SHARED_WORDS = `
  Songs|Albums|Artists|Genres|Folders|Inbox|Checkup|Lyrics|Changes to your files|Statistics|Settings
  Playlists|For right now|On repeat|Recently added|Rediscover|Most played|Never played|Fewer|More
  Keep as playlist|Add a playlist|Title|Artist|Album|Genre|Plays|Length|No songs match
  Needs you|Ready|Leave out|Keep both|Nothing new|You already have this song|a guest on this song?
  to review|Ignore|Add cover|Remove|Everything is in order|There is no cover art
  The filename does not match the tags|Guests belong to the artists, not in the title
  Bring back|Undo|Nothing to undo|Undo them for|Different in each song|Discard
  Listened|Different songs|Heard for the first time|Skipped|Days in a row|Listening|Around the clock
  Week|Month|Year|All time|Appearance|Make it yours.|From the cover|Original|Opus|Copy|Format
  Slowed + reverb|Nightcore|Speed|Pitch|Reverb|Room size|Frequencies|Advanced|Pitch follows speed
  Speed, pitch and reverb|Mini player|Change shape|Full window
`;

function sourcesIn(folder: string, endings: RegExp): string {
  const files = readdirSync(`${ROOT}/${folder}`, { recursive: true, encoding: "utf8" });
  return files.filter((file) => endings.test(file)).map((file) => readFileSync(`${ROOT}/${folder}/${file}`, "utf8")).join();
}

test("the page speaks the language of the app", () => {
  const words = SHARED_WORDS.split(/[|\n]/).map((word) => word.trim()).filter(Boolean);
  const [app, page] = [sourcesIn("src", /\.(rs|slint)$/), sourcesIn("site/src", /\.tsx?$/)];
  const isIn = (source: string, start: string) => (word: string) =>
    new RegExp(`(${start})(?<!\\w)${word.replaceAll(/[?+.]/g, "\\$&")}(?!\\w)`, "m").test(source);
  const isInApp = isIn(app, '"[^"\\n]*');
  const isOnPage = isIn(page, '["`][^"`\\n]*|>|^ +');
  expect(words.filter((word) => !isInApp(word)), "gone from the app").toEqual([]);
  expect(words.filter((word) => !isOnPage(word)), "gone from the page").toEqual([]);
});

test("links lead where the app leads", () => {
  const preferences = readFileSync(`${ROOT}/src/app/preferences.rs`, "utf8");
  expect(preferences).toContain(`"${REPOSITORY}"`);
  expect(preferences).toContain(`"${SUPPORT}"`);
});

test("effects and texture follow the app", () => {
  const effects = readFileSync(`${ROOT}/src/lib/playback/effects/mod.rs`, "utf8");
  const speeds = Array.from(effects.matchAll(/Self::(?:Slowed|Nightcore) => ([\d.]+),/g), ([, speed]) => Number(speed));
  expect(speeds).toEqual([effectsOf("Slowed + reverb").speed, effectsOf("Nightcore").speed]);
  const thresholds = (source: string) =>
    source.match(/BAYER[^=]*=([^;]+)\]/)?.[1]?.match(/\d+/g)?.slice(0, 64);
  const texture = thresholds(readFileSync(`${ROOT}/src/app/player/texture/scene.rs`, "utf8"));
  expect(texture).toHaveLength(64);
  expect(thresholds(readFileSync(`${ROOT}/site/src/dither/scene.ts`, "utf8"))).toEqual(texture);
});

test("the readme tells the same measurements", () => {
  const table = readFileSync(`${ROOT}/README.md`, "utf8").replaceAll("*", "");
  for (const [measure, unit] of [["start", " ms"], ["restingMemory", " MB"], ["playingMemory", " MB"]] as const) {
    expect(table).toContain(Object.values(benchmarks[measure]).map((value) => `${value}${unit}`).join(" | "));
  }
});
