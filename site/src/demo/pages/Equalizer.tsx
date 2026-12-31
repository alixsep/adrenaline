import { type KeyboardEvent, type PointerEvent, useRef } from "react";

import {
  type Band,
  bandsOf,
  CURVES,
  type Curve,
  HIGHEST,
  LOWEST,
  MOST_GAIN,
  responseAt,
} from "../../player/equalizer";
import { usePlayback, usePlayer } from "../../player/Stage";
import { Choice } from "../../widgets/Choice";
import styles from "./Equalizer.module.css";

const WIDTH = 1000;
const HEIGHT = 300;
const POINTS = 160;
const OCTAVES = Math.log2(HIGHEST / LOWEST);
const DECADES = [50, 100, 200, 500, 1000, 2000, 5000, 10_000];

const xOf = (frequency: number) => (Math.log2(frequency / LOWEST) / OCTAVES) * WIDTH;
const yOf = (gain: number) => HEIGHT / 2 - (gain / (MOST_GAIN + 3)) * (HEIGHT / 2);
const clamp = (value: number, least: number, most: number) => Math.min(most, Math.max(least, value));

function nameOf(frequency: number): string {
  return frequency < 1000 ? `${Math.round(frequency)} Hz` : `${(frequency / 1000).toFixed(1)} kHz`;
}

function pathOf(bands: readonly Band[]): string {
  const points = Array.from({ length: POINTS + 1 }, (_, point) => {
    const frequency = LOWEST * 2 ** ((point / POINTS) * OCTAVES);
    return `${xOf(frequency).toFixed(1)},${yOf(responseAt(frequency, bands)).toFixed(1)}`;
  });
  return `M${points.join("L")}`;
}

export function Equalizer() {
  const player = usePlayer();
  const { bands } = usePlayback();
  const area = useRef<HTMLDivElement>(null);
  const curve = pathOf(bands);
  const chosen = CURVES.find((name) => bandsOf(name).every(({ gain, frequency }, index) => {
    const band = bands[index];
    return band?.gain === gain && band.frequency === frequency;
  }));
  const change = (changed: number, band: Band) =>
    player.change({ bands: bands.map((present, index) => (index === changed ? band : present)) });

  const drag = (event: PointerEvent<HTMLButtonElement>, index: number) => {
    if (!event.currentTarget.hasPointerCapture(event.pointerId) || !area.current) {
      return;
    }
    const { left, top, width, height } = area.current.getBoundingClientRect();
    const across = clamp((event.clientX - left) / width, 0, 1);
    const down = clamp((event.clientY - top) / height, 0, 1);
    const gain = clamp((0.5 - down) * 2 * (MOST_GAIN + 3), -MOST_GAIN, MOST_GAIN);
    change(index, { frequency: LOWEST * 2 ** (across * OCTAVES), gain });
  };
  const press = (event: KeyboardEvent, index: number, { frequency, gain }: Band) => {
    const [octaves, decibels] =
      { ArrowUp: [0, 1], ArrowDown: [0, -1], ArrowLeft: [-0.1, 0], ArrowRight: [0.1, 0] }[event.key] ?? [];
    if (octaves !== undefined && decibels !== undefined) {
      event.preventDefault();
      change(index, {
        frequency: clamp(frequency * 2 ** octaves, LOWEST, HIGHEST),
        gain: clamp(gain + decibels, -MOST_GAIN, MOST_GAIN),
      });
    }
  };

  return (
    <div className={styles.equalizer}>
      <div className={styles.head}>
        <p>Drag the points to shape the sound</p>
        <Choice<Curve>
          label="Curve"
          options={CURVES}
          chosen={chosen}
          onChoose={(name) => player.change({ bands: bandsOf(name) })}
        />
      </div>
      <div ref={area} className={styles.area}>
        <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} preserveAspectRatio="none" aria-hidden>
          {DECADES.map((frequency) => (
            <path key={frequency} className={styles.grid} d={`M${xOf(frequency)},0V${HEIGHT}`} />
          ))}
          {[-10, -5, 5, 10].map((gain) => (
            <path key={gain} className={styles.grid} d={`M0,${yOf(gain)}H${WIDTH}`} />
          ))}
          <path className={styles.middle} d={`M0,${HEIGHT / 2}H${WIDTH}`} />
          <path className={styles.fill} d={`${curve}V${HEIGHT / 2}H0Z`} />
          <path className={styles.curve} d={curve} />
        </svg>
        {bands.map((band, index) => (
          <button
            // The bands keep their order, so their place is who they are.
            key={index}
            type="button"
            role="slider"
            className={styles.point}
            style={{ left: `${xOf(band.frequency) / (WIDTH / 100)}%`, top: `${yOf(band.gain) / (HEIGHT / 100)}%` }}
            aria-label={nameOf(band.frequency)}
            aria-valuemin={-MOST_GAIN}
            aria-valuemax={MOST_GAIN}
            aria-valuenow={Math.round(band.gain)}
            aria-valuetext={`${band.gain.toFixed(1)} decibels`}
            onPointerDown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
            onPointerMove={(event) => drag(event, index)}
            onKeyDown={(event) => press(event, index, band)}
          />
        ))}
        {DECADES.map((frequency) => (
          <span key={frequency} className={styles.mark} style={{ left: `${xOf(frequency) / (WIDTH / 100)}%` }}>
            {frequency < 1000 ? frequency : `${frequency / 1000}k`}
          </span>
        ))}
      </div>
    </div>
  );
}
