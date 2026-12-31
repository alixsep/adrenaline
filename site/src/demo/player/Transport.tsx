import { Icon } from "../../widgets/Icon";
import { usePlayback, usePlayer } from "../../player/Stage";
import { IconButton } from "../../widgets/IconButton";
import styles from "./Transport.module.css";

export function Transport({ size = 18 }: { size?: number }) {
  const player = usePlayer();
  const { isPlaying } = usePlayback();
  return (
    <>
      <IconButton icon="previous" label="Previous" keys="Ctrl Left" size={size} onPress={() => player.skip(-1)} />
      <button
        type="button"
        className={styles.play}
        aria-label={isPlaying ? "Pause" : "Play"}
        onClick={() => player.toggle()}
      >
        <Icon name={isPlaying ? "pause" : "play"} size={22} />
      </button>
      <IconButton icon="next" label="Next" keys="Ctrl Right" size={size} onPress={() => player.skip(1)} />
    </>
  );
}
