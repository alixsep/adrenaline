import { type KeyboardEvent, useLayoutEffect, useRef } from "react";

import type { Player } from "../../player/player";
import { useMoment, usePlayback, usePlayer } from "../../player/Stage";
import { lyrics } from "../../player/songs";
import styles from "./Lyrics.module.css";

const CENTRE = 0.42;

function currentLine({ song, time }: Player): number {
  return lyrics[song.title]?.findLastIndex(({ seconds }) => seconds <= time) ?? -1;
}

export function Lyrics() {
  usePlayback();
  const player = usePlayer();
  const current = useMoment(currentLine);
  const text = useRef<HTMLUListElement>(null);
  const lines = lyrics[player.song.title];

  useLayoutEffect(() => {
    const list = text.current;
    const page = list?.parentElement;
    if (!list || !page) {
      return;
    }
    const follow = () => {
      const line = list.children[Math.max(0, current)] as HTMLElement;
      const middle = line.offsetTop + line.offsetHeight / 2;
      list.style.translate = `0 ${Math.round(Math.min(0, page.clientHeight * CENTRE - middle))}px`;
    };
    const sizes = new ResizeObserver(follow);
    sizes.observe(page);
    follow();
    return () => sizes.disconnect();
  }, [current, lines]);

  const press = (event: KeyboardEvent) => {
    const line = lines?.[current + ({ ArrowUp: -1, ArrowDown: 1 }[event.key] ?? 0)];
    if (line && event.key.startsWith("Arrow")) {
      event.preventDefault();
      player.seek(line.seconds);
    }
  };

  return (
    <div className={styles.lyrics} data-nosnippet>
      {lines ? (
        <ul ref={text} className={styles.text} onKeyDown={press}>
          {lines.map(({ seconds, words }, index) => (
            <li key={seconds}>
              <button
                type="button"
                className={index < current ? styles.past : styles.line}
                aria-current={index === current}
                tabIndex={index === Math.max(0, current) ? 0 : -1}
                onClick={() => player.seek(seconds)}
              >
                {words}
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className={styles.none}>
          <b>No lyrics yet</b>
          The real one would look online.
        </p>
      )}
    </div>
  );
}
