import { Icon, type IconName } from "../../widgets/Icon";
import { isHeard, percent, summaryOf } from "../../player/effects";
import type { Order } from "../../player/player";
import { usePlayback, usePlayer, useSeconds } from "../../player/Stage";
import { clock } from "../../player/songs";
import styles from "./DeckControls.module.css";
import { EffectsPanel } from "./EffectsPanel";
import { IconButton } from "../../widgets/IconButton";
import { Slider } from "../../widgets/Slider";
import { Transport } from "./Transport";
import { useWindow } from "../window/Window";

const ORDER_ICONS: Record<Order, IconName> = {
  "In order": "shuffle",
  Shuffle: "shuffle",
  "Repeat everything": "repeat",
  "Repeat this song": "repeat-one",
};
const VOLUME_BEFORE_MUTING = 0.8;

function EffectsButton() {
  const { effects } = usePlayback();
  const { isPanelOpen, openPanel } = useWindow();
  const words = "Speed, pitch and reverb";
  return (
    <div className={styles.effects}>
      {isHeard(effects) ? (
        <button
          type="button"
          className={styles.heard}
          aria-label={`${words}: ${summaryOf(effects)}`}
          aria-expanded={isPanelOpen}
          onClick={() => openPanel(!isPanelOpen)}
        >
          <Icon name="effects" size={18} />
          <span>{summaryOf(effects)}</span>
        </button>
      ) : (
        <IconButton icon="effects" label={words} isQuiet isOpen={isPanelOpen} onPress={() => openPanel(!isPanelOpen)} />
      )}
      {isPanelOpen && (
        <div className={styles.panel}>
          <EffectsPanel />
        </div>
      )}
    </div>
  );
}

function Volume() {
  const player = usePlayer();
  const { volume } = usePlayback();
  const isMuted = volume === 0;
  return (
    <div className={styles.volume}>
      <IconButton
        icon={isMuted ? "muted" : "volume"}
        label={isMuted ? "Unmute" : "Mute"}
        onPress={() => player.change({ volume: isMuted ? VOLUME_BEFORE_MUTING : 0 })}
      />
      <Slider label="Volume" value={volume} shown={percent(volume)} onMove={(place) => player.change({ volume: place })} />
    </div>
  );
}

function WindowButtons() {
  const { isFull, change, toggleFull } = useWindow();
  return (
    <div className={styles.buttons}>
      <IconButton icon="mini" label="Mini player" keys="Ctrl M" size={16} onPress={() => change("mini")} />
      <IconButton icon="minimize" label="Minimize" size={14} onPress={() => change("minimized")} />
      <IconButton icon="maximize" label={isFull ? "Restore" : "Maximize"} size={14} onPress={toggleFull} />
      <IconButton icon="close" label="Close" size={14} isLast onPress={() => change("closed")} />
    </div>
  );
}

export function DeckControls() {
  const player = usePlayer();
  const { order } = usePlayback();
  const seconds = useSeconds();
  return (
    <div className={styles.controls}>
      <EffectsButton />
      <Transport size={22} />
      <IconButton
        icon={ORDER_ICONS[order]}
        label={order}
        isQuiet={order === "In order"}
        onPress={() => player.changeOrder()}
      />
      <p className={styles.clock}>
        {clock(seconds)}
        <span>/ {clock(player.song.seconds)}</span>
      </p>
      <div className={styles.window}>
        <WindowButtons />
        <Volume />
      </div>
    </div>
  );
}
