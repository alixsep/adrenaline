import { type ChangeEvent, type CSSProperties, type PointerEvent, useRef } from "react";

import styles from "./Slider.module.css";

const SETTLES_WITHIN = 3;

interface Props {
  label: string;
  /** From 0 to 1, like everything about a slider. */
  value: number;
  shown: string;
  /** The value that changes nothing. The bar grows from there, and the handle settles on it. */
  rest?: number;
  onMove: (value: number) => void;
}

export function Slider({ label, value, shown, rest = 0, onMove }: Props) {
  const bar = { "--from": Math.min(rest, value), "--to": Math.max(rest, value) } as CSSProperties;
  const move = ({ currentTarget }: ChangeEvent<HTMLInputElement>) => {
    const place = currentTarget.valueAsNumber;
    const isNear = Math.abs(place - rest) * currentTarget.clientWidth <= SETTLES_WITHIN;
    onMove(isNear && Math.abs(value - rest) > Math.abs(place - rest) ? rest : place);
  };
  return (
    <input
      className={styles.slider}
      style={bar}
      type="range"
      aria-label={label}
      aria-valuetext={shown}
      min={0}
      max={1}
      step={0.002}
      value={value}
      onChange={move}
    />
  );
}

interface RangeProps {
  low: number;
  high: number;
  shown: string;
  onLowMove: (value: number) => void;
  onHighMove: (value: number) => void;
}

/** Keeps what lies between two handles. The nearer one follows the pointer. */
export function RangeSlider({ low, high, shown, onLowMove, onHighMove }: RangeProps) {
  const holdsHigh = useRef(false);
  const move = (place: number) =>
    holdsHigh.current ? onHighMove(Math.max(place, low)) : onLowMove(Math.min(place, high));
  const follow = (event: PointerEvent<HTMLDivElement>) => {
    const { left, width } = event.currentTarget.getBoundingClientRect();
    const place = Math.min(Math.max(0, (event.clientX - left) / width), 1);
    if (event.type === "pointerdown") {
      event.currentTarget.setPointerCapture(event.pointerId);
      holdsHigh.current = Math.abs(place - high) < Math.abs(place - low);
    }
    if (event.buttons === 1) {
      move(place);
    }
  };
  const handles = [
    { label: "Cut lows", value: low, isHigh: false },
    { label: "Cut highs", value: high, isHigh: true },
  ];
  return (
    <div
      className={styles.range}
      style={{ "--from": low, "--to": high } as CSSProperties}
      onPointerDown={follow}
      onPointerMove={follow}
    >
      {handles.map(({ label, value, isHigh }) => (
        <input
          key={label}
          type="range"
          aria-label={label}
          aria-valuetext={shown}
          min={0}
          max={1}
          step={0.01}
          value={value}
          onChange={({ currentTarget }) => {
            holdsHigh.current = isHigh;
            move(currentTarget.valueAsNumber);
          }}
        />
      ))}
    </div>
  );
}
