import { type ReactNode, useRef } from "react";

import benchmarks from "../../content/benchmarks.json";
import { usePlayback, usePlayer } from "../../player/Stage";
import styles from "./Away.module.css";
import { MiniBox } from "../player/MiniPlayer";

const GOODBYES = [
  { line: "Why did you close it?", answer: "Open it again" },
  { line: "You did it again.", answer: "It slipped" },
  { line: "Was it something I played?", answer: "No, play on" },
  { line: `Yes, it closes in ${benchmarks.millisecondsToClose} ms. You can stop checking.`, answer: "Once more" },
  { line: "Fine. There is a real one with a real close button.", answer: "Open this one anyway" },
];
const SHAPES = [
  { width: 480, height: 137 },
  { width: 480, height: 66 },
  { width: 230, height: 230 },
  { width: 280, height: 440 },
] as const;

function Away({ line, children }: { line: string; children: ReactNode }) {
  return (
    <div className={styles.away}>
      <p className={styles.line} role="status">
        {line}
      </p>
      <div className={styles.answers}>{children}</div>
    </div>
  );
}

export function Closed({ times, onOpen }: { times: number; onOpen: () => void }) {
  const goodbye = GOODBYES[Math.min(times, GOODBYES.length) - 1];
  return (
    <Away line={goodbye?.line ?? ""}>
      <button type="button" className={styles.answer} onClick={onOpen}>
        {goodbye?.answer}
      </button>
      {times >= GOODBYES.length && (
        <a className={styles.quiet} href="#download">
          Get the real one
        </a>
      )}
    </Away>
  );
}

export function Minimized({ onOpen }: { onOpen: () => void }) {
  usePlayback();
  const { title, cover } = usePlayer().song;
  return (
    <Away line="Out of sight, still playing.">
      <button type="button" className={styles.task} aria-label="Bring the window back" onClick={onOpen}>
        <img src={cover} width={36} height={36} alt="" />
        {title}
      </button>
    </Away>
  );
}

export function Shrunk({ onOpen, onClose }: { onOpen: () => void; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const shape = useRef(0);
  const changeShape = () => {
    shape.current = (shape.current + 1) % SHAPES.length;
    const { width, height } = SHAPES[shape.current] ?? SHAPES[0];
    box.current?.style.setProperty("width", `${width}px`);
    box.current?.style.setProperty("height", `${height}px`);
  };
  return (
    <div className={styles.shrunk}>
      <p>Drag its corner. It has a face for every size.</p>
      <div ref={box} className={styles.mini} style={SHAPES[0]}>
        <MiniBox onShape={changeShape} onFull={onOpen} onClose={onClose} />
      </div>
    </div>
  );
}
