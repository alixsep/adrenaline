import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";

import type { Player } from "../../player/player";
import { usePlayer, useSeconds } from "../../player/Stage";
import { clock } from "../../player/songs";
import { Tooltip } from "../../widgets/Tooltip";
import styles from "./Waveform.module.css";

const BAR = 2;
const BAR_AND_GAP = 3;
const STEP = 5;
const INK = "12, 12, 13";
const ROOM_FOR_TIME = 60;

function draw(canvas: HTMLCanvasElement, player: Player): void {
  const context = canvas.getContext("2d");
  if (!context) {
    return;
  }
  const { levels, seconds } = player.song;
  const { clientWidth: width, clientHeight: height } = canvas;
  const scale = window.devicePixelRatio;
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  context.scale(scale, scale);
  const played = (player.time / seconds) * width;
  const bars = Math.ceil(width / BAR_AND_GAP);
  for (let bar = 0; bar < bars; bar += 1) {
    const start = Math.floor((bar * levels.length) / bars);
    const end = Math.max(start + 1, Math.floor(((bar + 1) * levels.length) / bars));
    const level = Math.max(...levels.slice(start, end));
    const tall = Math.max(BAR, Math.round(level * height));
    const x = bar * BAR_AND_GAP;
    context.fillStyle = `rgba(${INK}, ${x < played ? 0.92 : 0.36})`;
    context.fillRect(x, height - tall, BAR, tall);
  }
}

export function Waveform() {
  const reference = useRef<HTMLCanvasElement>(null);
  const [pointed, setPointed] = useState<{ x: number; width: number }>();
  const player = usePlayer();
  const seconds = useSeconds();

  useEffect(() => {
    const canvas = reference.current;
    if (!canvas) {
      return;
    }
    const repaint = () => draw(canvas, player);
    const sizes = new ResizeObserver(repaint);
    sizes.observe(canvas);
    const forget = player.onPaint(repaint);
    return () => {
      sizes.disconnect();
      forget();
    };
  }, [player]);

  const secondsAt = ({ x, width }: { x: number; width: number }) => (x / width) * player.song.seconds;
  const point = (event: PointerEvent<HTMLElement>) => {
    const { left, width } = event.currentTarget.getBoundingClientRect();
    const place = { x: Math.min(Math.max(0, Math.round(event.clientX - left)), width - 1), width };
    setPointed(place);
    if (event.type === "pointerdown") {
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    if (event.buttons === 1) {
      player.seek(secondsAt(place));
    }
  };
  const press = (event: KeyboardEvent) => {
    const step = { ArrowLeft: -STEP, ArrowRight: STEP }[event.key];
    if (step) {
      event.preventDefault();
      player.seek(player.time + step);
    }
  };

  return (
    <div
      className={styles.waveform}
      role="slider"
      tabIndex={0}
      aria-label="Position in the song"
      aria-valuemin={0}
      aria-valuemax={Math.floor(player.song.seconds)}
      aria-valuenow={seconds}
      aria-valuetext={clock(seconds)}
      onPointerDown={point}
      onPointerMove={point}
      onPointerLeave={() => setPointed(undefined)}
      onKeyDown={press}
    >
      <canvas ref={reference} />
      {pointed && (
        <span className={styles.pointed} style={{ left: pointed.x }}>
          <Tooltip
            text={clock(secondsAt(pointed))}
            className={pointed.x + ROOM_FOR_TIME > pointed.width ? styles.before : styles.after}
          />
        </span>
      )}
    </div>
  );
}
