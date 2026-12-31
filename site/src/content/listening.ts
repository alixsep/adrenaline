export interface Bar {
  label: string;
  name: string;
  minutes: number;
}

interface Listening {
  bars: readonly Bar[];
  songs: number;
  firsts: number;
  skipped: string;
  change: string;
}

export type Range = "Week" | "Month" | "Year" | "All time";
export const RANGES: readonly Range[] = ["Week", "Month", "Year", "All time"];
export const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS = "January February March April May June July August September October November December".split(" ");
const MINUTES_OF_A_SONG = 3.3;

/** Looks random, and is the same in every browser and on every visit. */
const luck = (seed: number) => ((seed * 7919 + seed * seed * 31) % 101) / 100;

/** A day of December 2026, which began on a Tuesday. */
function dayOf(day: number): Bar {
  const weekday = day % 7;
  return {
    label: `${day} Dec`,
    name: `${WEEKDAYS[weekday]} ${day} December`,
    minutes: Math.round(20 + 60 * luck(day) + (weekday > 4 ? 30 : 0)),
  };
}

const days = Array.from({ length: 30 }, (_, index) => dayOf(index + 1));
const months = MONTHS.map((name, index) => ({
  label: name.slice(0, 3),
  name,
  minutes: Math.round(1100 + 900 * luck(index + 3)),
}));
const years = [
  { label: "2024", name: "2024", minutes: 9_840 },
  { label: "2025", name: "2025", minutes: 15_320 },
  { label: "2026", name: "2026", minutes: months.reduce((sum, { minutes }) => sum + minutes, 0) },
];

export const listening: Record<Range, Listening> = {
  Week: { bars: days.slice(-7), songs: 74, firsts: 6, skipped: "5%", change: "12% more than before" },
  Month: { bars: days, songs: 218, firsts: 31, skipped: "7%", change: "3% less than before" },
  Year: { bars: months, songs: 1_204, firsts: 389, skipped: "8%", change: "21% more than before" },
  "All time": { bars: years, songs: 2_967, firsts: 2_967, skipped: "9%", change: "" },
};

const heard = WEEKDAYS.map((_, weekday) =>
  Array.from({ length: 24 }, (_, hour) => {
    const isAsleep = hour > 1 && hour < 8;
    const evening = Math.max(0, 1 - Math.abs(hour - 18) / 11);
    const level = evening * (0.45 + 0.55 * luck(weekday * 24 + hour + 1)) * (weekday > 4 ? 1 : 0.85);
    return isAsleep ? 0 : level;
  }),
);
const loudest = Math.max(...heard.flat());

/** How much was heard in each hour of each weekday, from 0 to 1. */
export const hours = heard.map((day) => day.map((level) => Math.round((100 * level) / loudest) / 100));

export function busiestHour(): string {
  const weekday = hours.findIndex((day) => day.includes(1));
  return `${WEEKDAYS[weekday]}s at ${hours[weekday]?.indexOf(1)}:00`;
}

export const totalOf = (bars: readonly Bar[]) => bars.reduce((sum, { minutes }) => sum + minutes, 0);
export const playsIn = (minutes: number) => Math.round(minutes / MINUTES_OF_A_SONG);
export const most = (bars: readonly Bar[]) => bars.reduce((one, other) => (other.minutes > one.minutes ? other : one));

export function time(minutes: number): string {
  const [whole, rest] = [Math.floor(minutes / 60), minutes % 60];
  return whole === 0 ? `${rest} min` : whole < 100 ? `${whole} h ${rest} min` : `${whole.toLocaleString("en")} h`;
}
