import { type CSSProperties, useState } from "react";

import { usePlayer } from "../../player/Stage";
import { indexOf, songs } from "../../player/songs";
import { Choice } from "../../widgets/Choice";
import { type Bar, busiestHour, hours, listening, most, playsIn, type Range, RANGES, time, totalOf, WEEKDAYS } from "../../content/listening";
import { PageHeader } from "../../widgets/PageHeader";
import styles from "./Statistics.module.css";

const LABELS = 10;
const part = (value: number) => ({ "--part": value }) as CSSProperties;

function Figure({ label, value, note }: { label: string; value: string; note: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
      <dd>{note}</dd>
    </div>
  );
}

function Timeline({ bars }: { bars: readonly Bar[] }) {
  const [pointed, setPointed] = useState<Bar>();
  const top = most(bars);
  const step = Math.ceil(bars.length / LABELS);
  const note = `${(pointed ?? top).name}, ${time((pointed ?? top).minutes)}`;
  return (
    <section aria-label="Listening">
      <p className={styles.heading}>
        Listening <small>{pointed ? note : `Most: ${note}`}</small>
      </p>
      <ul className={styles.bars} onPointerLeave={() => setPointed(undefined)}>
        {bars.map((bar, index) => (
          <li
            key={bar.name}
            className={pointed && pointed !== bar ? styles.dim : undefined}
            style={part(bar.minutes / top.minutes)}
            aria-label={`${bar.name}, ${time(bar.minutes)}`}
            onPointerEnter={() => setPointed(bar)}
          >
            {index % step === 0 && <span>{bar.label}</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}

function Clock() {
  const [pointed, setPointed] = useState<string>();
  return (
    <section aria-label="Around the clock">
      <p className={styles.heading}>
        Around the clock <small>{pointed ?? `Most: ${busiestHour()}`}</small>
      </p>
      <div className={styles.clock} aria-hidden onPointerLeave={() => setPointed(undefined)}>
        {hours.map((levels, weekday) => {
          const day = WEEKDAYS[weekday];
          return [
            <span key={day}>{day?.slice(0, 3)}</span>,
            ...levels.map((level, hour) => (
              <i
                key={`${day} ${hour}`}
                style={part(level)}
                onPointerEnter={() => setPointed(`${day}s at ${hour}:00: ${time(Math.round(level * 95))}`)}
              />
            )),
          ];
        })}
        {[0, 6, 12, 18].map((hour) => (
          <small key={hour} style={{ gridColumn: `${hour + 2} / span 6` }}>
            {hour}:00
          </small>
        ))}
      </div>
    </section>
  );
}

function Leaders({ plays }: { plays: number }) {
  const player = usePlayer();
  const leaders = [...songs].sort((one, other) => other.plays - one.plays);
  const all = leaders.reduce((sum, song) => sum + song.plays, 0);
  const playsOf = (song: { plays: number }) => Math.max(1, Math.round((song.plays / all) * plays * 0.4));
  return (
    <section aria-label="Songs">
      <p className={styles.heading}>Songs</p>
      <ul className={styles.leaders}>
        {leaders.map((song) => (
          <li key={song.title}>
            <button
              type="button"
              style={part(song.plays / (leaders[0]?.plays ?? 1))}
              onClick={() => player.play(indexOf(song.title))}
            >
              <img src={song.cover} width={44} height={44} alt="" loading="lazy" />
              <span>
                {song.title}
                <small>{song.artist}</small>
              </span>
              <span>{playsOf(song).toLocaleString("en")}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function Statistics() {
  const [range, setRange] = useState<Range>("Month");
  const { bars, songs: different, firsts, skipped, change } = listening[range];
  const minutes = totalOf(bars);
  const plays = playsIn(minutes);
  return (
    <div className={styles.statistics}>
      <PageHeader title="Statistics" subtitle="A song counts as played after 10% of it.">
        <Choice label="Time" options={RANGES} chosen={range} onChoose={setRange} />
      </PageHeader>
      <dl className={styles.figures}>
        <Figure label="Listened" value={time(minutes)} note={change} />
        <Figure label="Plays" value={plays.toLocaleString("en")} note={change} />
        <Figure label="Different songs" value={different.toLocaleString("en")} note="" />
        <Figure label="Heard for the first time" value={firsts.toLocaleString("en")} note="" />
        <Figure label="Skipped" value={skipped} note="" />
        <Figure label="Days in a row" value="41" note="Longest 97" />
      </dl>
      <div className={styles.parts}>
        <div>
          <Timeline key={range} bars={bars} />
          <Clock />
        </div>
        <Leaders plays={plays} />
      </div>
    </div>
  );
}
