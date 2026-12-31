import type { ReactNode } from "react";

import { Dither } from "../dither/Dither";
import type { Start } from "../player/player";
import { Stage } from "../player/Stage";
import styles from "./Poster.module.css";

interface Props {
  start: Start;
  head: ReactNode;
  children: ReactNode;
}

/** A wall in the colour of a song, with a working part of the app on its lower edge. */
export function Poster({ start, head, children }: Props) {
  return (
    <Stage start={start} className={styles.poster}>
      <div className={styles.wall}>
        <Dither cell={6} />
      </div>
      <div className={styles.content}>
        <div className={styles.head}>{head}</div>
        <div className={styles.demo}>{children}</div>
      </div>
    </Stage>
  );
}
