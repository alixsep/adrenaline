import { type CSSProperties, useState } from "react";

import benchmarks from "../content/benchmarks.json";
import { REPOSITORY } from "../downloads";
import { Feature } from "./Feature";
import styles from "./Performance.module.css";

type Measure = Exclude<keyof typeof benchmarks, "players" | "measured" | "millisecondsToClose">;
type Player = keyof (typeof benchmarks)["start"];
type Unit = "ms" | "s" | "MB" | "%";

const CHARTS: readonly { measure: Measure; title: string; about: string; unit: Unit }[] = [
  { measure: "start", title: "Opens", about: "From the start of the program to its window", unit: "ms" },
  { measure: "scan", title: "Knows your songs", about: "From the first start until the library is read", unit: "s" },
  { measure: "restingMemory", title: "Memory at rest", about: "Open, with nothing playing", unit: "MB" },
  { measure: "playingMemory", title: "Memory with music", about: "While a song plays", unit: "MB" },
  { measure: "restingProcessor", title: "Processor at rest", about: "Share of one core, in view, nothing playing", unit: "%" },
  { measure: "minimizedProcessor", title: "Processor minimized", about: "Share of one core, nothing playing", unit: "%" },
  { measure: "playingProcessor", title: "Processor with music", about: "Share of one core, while a song plays", unit: "%" },
  { measure: "installed", title: "Installed", about: "Elisa also needs the KDE libraries it shares", unit: "MB" },
];

function shown(value: number, unit: Unit): string {
  if (unit === "%") {
    return `${value.toFixed(1)}%`;
  }
  return unit === "s" ? `${(value / 1000).toFixed(1)} s` : `${value} ${unit}`;
}

function Chart({ measure, title, about, unit }: (typeof CHARTS)[number]) {
  const [races, setRaces] = useState(0);
  const values = benchmarks[measure];
  const most = Math.max(...Object.values(values));
  const isTime = unit === "ms" || unit === "s";
  return (
    <div className={styles.chart}>
      <h3>{title}</h3>
      {isTime && (
        <button type="button" className={styles.race} onClick={() => setRaces(races + 1)}>
          See it in real time
        </button>
      )}
      <p>{about}</p>
      <dl key={races} className={races > 0 ? styles.racing : undefined}>
        {benchmarks.players.map(({ key, name }) => {
          const value = values[key as Player];
          const bar = { "--part": value / most, "--time": `${value}ms` } as CSSProperties;
          return (
            <div key={key} className={key === "adrenaline" ? styles.ours : styles.other} style={bar}>
              <dt>{name}</dt>
              <dd>{shown(value, unit)}</dd>
            </div>
          );
        })}
      </dl>
    </div>
  );
}

export function Performance() {
  const { measured } = benchmarks;
  return (
    <Feature
      start={{ song: "The Ringer", seconds: 120 }}
      title="Light"
      text="Measured beside two good players that also run on Linux. Shorter bars are better, in every chart."
    >
      <div className={styles.charts}>
        {CHARTS.map((chart) => (
          <Chart key={chart.measure} {...chart} />
        ))}
      </div>
      <p className={styles.method}>
        Medians of {measured.rounds} rounds on {measured.date}, each player with the same {measured.songs.toLocaleString("en")}{" "}
        songs, already in the file cache, in a clean session:{" "}
        {benchmarks.players.map(({ name, version }) => `${name} ${version}`).join(", ")}. {measured.machine}. Shared memory is divided between the programs that share it. Do not take
        our word for it, <a href={`${REPOSITORY}/tree/main/benchmarks`}>run it yourself</a>.
      </p>
    </Feature>
  );
}
