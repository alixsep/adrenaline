import { Dither } from "../../dither/Dither";
import { usePlayback, usePlayer } from "../../player/Stage";
import styles from "./Deck.module.css";
import { DeckControls } from "./DeckControls";
import { Waveform } from "./Waveform";

export function Deck() {
  usePlayback();
  const { title, artist, album, cover } = usePlayer().song;
  return (
    <div className={styles.deck}>
      <Dither />
      <img className={styles.cover} src={cover} width={136} height={136} alt={`Cover of ${album}`} />
      <div className={styles.names}>
        <p className={styles.title}>{title}</p>
        <p className={styles.credits}>
          <b>{artist}</b>
          <span>{album}</span>
        </p>
      </div>
      <DeckControls />
      <div className={styles.waveform}>
        <Waveform />
      </div>
    </div>
  );
}
