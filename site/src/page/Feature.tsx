import type { ReactNode } from "react";

import type { Start } from "../player/player";
import styles from "./Feature.module.css";
import { Poster } from "./Poster";

interface Props {
  start: Start;
  title: string;
  text: string;
  children: ReactNode;
}

export function Feature({ start, title, text, children }: Props) {
  const head = (
    <div className={styles.head}>
      <h2>{title}</h2>
      <p>{text}</p>
    </div>
  );
  return (
    <section aria-label={title}>
      <Poster start={start} head={head}>
        {children}
      </Poster>
    </section>
  );
}
