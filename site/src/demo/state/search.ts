import type { Song } from "../../player/songs";

type Test = (song: Song) => boolean;

const plain = (text: string) => text.toLowerCase().replaceAll(/[^\p{L}\p{N}]/gu, "");

const TEXTS: Record<string, (song: Song) => readonly string[]> = {
  title: ({ title }) => [title],
  artist: ({ artist }) => [artist],
  album: ({ album }) => [album],
  genre: ({ genres }) => genres,
  format: ({ format }) => [format],
};
const NUMBERS: Record<string, (song: Song) => number | undefined> = {
  year: ({ year }) => year,
  plays: ({ plays }) => plays,
  rating: ({ stars }) => stars,
  length: ({ seconds }) => seconds / 60,
  bitrate: ({ bitrate }) => bitrate,
};

function rangeOf(value: string): ((number: number) => boolean) | undefined {
  const parts = /^([<>]?)(\d+(?:\.\d+)?)(?:-(\d+(?:\.\d+)?))?$/.exec(value);
  if (!parts) {
    return undefined;
  }
  const [, sign, first, last] = parts;
  const least = Number(first);
  if (sign) {
    return (number) => (sign === ">" ? number > least : number < least);
  }
  return last ? (number) => number >= least && number <= Number(last) : (number) => Math.round(number) === least;
}

function testOf(term: string): Test {
  const [field = "", value = ""] = term.split(/:(.*)/);
  const texts = TEXTS[field.toLowerCase()];
  const number = NUMBERS[field.toLowerCase()];
  const isWithin = rangeOf(value);
  if (texts && value) {
    return (song) => texts(song).some((text) => plain(text).includes(plain(value)));
  }
  if (number && isWithin) {
    return (song) => isWithin(number(song) ?? Number.NaN);
  }
  return ({ title, artist, album }) => [title, artist, album].some((text) => plain(text).includes(plain(term)));
}

/** The search of the app: words, filters such as `year:>2015`, and a minus for what should not be there. */
export function searchFor(search: string): Test {
  const terms = (search.match(/(?:[^\s"]|"[^"]*"?)+/g) ?? []).map((term) => term.replaceAll('"', ""));
  const tests = terms.map((term) => {
    const isUnwanted = term.length > 1 && term.startsWith("-");
    const test = testOf(isUnwanted ? term.slice(1) : term);
    return (song: Song) => test(song) !== isUnwanted;
  });
  return (song) => tests.every((test) => test(song));
}
