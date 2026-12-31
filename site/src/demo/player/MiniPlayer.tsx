import { useState } from "react";

import { Dither } from "../../dither/Dither";
import type { Start } from "../../player/player";
import { Stage, usePlayback, usePlayer, useSeconds } from "../../player/Stage";
import { songAt, songs } from "../../player/songs";
import { IconButton } from "../../widgets/IconButton";
import styles from "./MiniPlayer.module.css";
import { Transport } from "./Transport";
import { Waveform } from "./Waveform";

interface Props {
  onShape?: () => void;
  onFull: () => void;
  onClose: () => void;
}

/** Fills the space it gets, and takes the face that suits its shape. */
export function MiniBox({ onShape, onFull, onClose }: Props) {
  const player = usePlayer();
  const { song } = usePlayback();
  const seconds = useSeconds();
  const { title, artist, cover, seconds: length } = player.song;
  const upNext = songs.map((_, step) => (song + 1 + step) % songs.length).slice(0, -1);
  return (
    <div className={styles.box}>
      <div className={styles.faces}>
        <Dither />
        <img className={styles.cover} src={cover} width={560} height={560} alt="" loading="lazy" />
        <div className={styles.names}>
          <p className={styles.title}>{title}</p>
          <p className={styles.artist}>{artist}</p>
        </div>
        <div className={styles.transport}>
          <Transport />
        </div>
        <div className={styles.waveform}>
          <Waveform />
        </div>
        <div className={styles.progress}>
          <span style={{ scale: `${seconds / length} 1` }} />
        </div>
        <ul className={styles.next}>
          {upNext.map((index) => {
            const { title, artist, cover } = songAt(index);
            return (
              <li key={title}>
                <button type="button" onClick={() => player.play(index)}>
                  <img src={cover} width={47} height={47} alt="" loading="lazy" />
                  <span>
                    {title}
                    <small>{artist}</small>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
        <div className={styles.buttons}>
          {onShape && <IconButton icon="shape" label="Change shape" size={14} onPress={onShape} />}
          <IconButton icon="expand" label="Full window" keys="Ctrl M" size={14} isLast onPress={onFull} />
          <IconButton icon="close" label="Close" size={14} isLast onPress={onClose} />
        </div>
      </div>
    </div>
  );
}

export function MiniPlayer({ start }: { start: Start }) {
  const [isClosed, setClosed] = useState(false);
  const showWindow = () => document.getElementById("top")?.scrollIntoView();
  return isClosed ? (
    <button type="button" className={styles.gone} onClick={() => setClosed(false)}>
      Bring it back
    </button>
  ) : (
    <Stage start={start}>
      <MiniBox onFull={showWindow} onClose={() => setClosed(true)} />
    </Stage>
  );
}
