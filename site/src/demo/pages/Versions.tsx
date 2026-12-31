import { Icon } from "../../widgets/Icon";
import { type Effects, effectsOf, percent, semitones, withPitch, withSpeed } from "../../player/effects";
import { usePlayback, usePlayer } from "../../player/Stage";
import { clock } from "../../player/songs";
import { EffectsPanel } from "../player/EffectsPanel";
import { PageHeader } from "../../widgets/PageHeader";
import styles from "./Versions.module.css";

const normal = effectsOf("Normal");
const unlinked = { ...normal, isLinked: false };
const VERSIONS: readonly { name: string; effects: Effects }[] = [
  { name: "As it was made", effects: normal },
  { name: "Slowed + reverb", effects: effectsOf("Slowed + reverb") },
  { name: "Slowed to a crawl", effects: withSpeed(effectsOf("Slowed + reverb"), 0.7) },
  { name: "Nightcore", effects: effectsOf("Nightcore") },
  { name: "Same speed, two semitones lower", effects: withPitch(unlinked, -2) },
  { name: "Faster, in the same key", effects: withSpeed(unlinked, 1.15) },
];

function described({ speed, pitch, room }: Effects): string {
  const parts = [`${speed.toFixed(2)}×`, semitones(pitch)];
  return [...parts, ...(room.amount > 0 ? [`${percent(room.amount)} reverb`] : [])].join(", ");
}

/** One file, and what it can sound like. */
export function Versions() {
  const player = usePlayer();
  const { effects } = usePlayback();
  const { title, artist, seconds, format, bitrate } = player.song;
  const isHeard = (version: Effects) =>
    version.speed === effects.speed && version.pitch === effects.pitch && version.room.amount === effects.room.amount;
  const own = VERSIONS.some((version) => isHeard(version.effects)) ? [] : [{ name: "Your own", effects }];
  return (
    <div className={styles.versions}>
      <div>
        <PageHeader
          title="1 file, 0 downloads"
          subtitle={`${artist} - ${title}.${format}, ${bitrate} kbit/s. The file itself never changes.`}
        />
        <ul>
          {[...VERSIONS, ...own].map((version) => (
            <li key={version.name}>
              <button
                type="button"
                aria-pressed={isHeard(version.effects)}
                onClick={() => player.change({ effects: version.effects, isPlaying: true })}
              >
                <Icon name={isHeard(version.effects) ? "volume" : "play"} size={16} />
                <span>{version.name}</span>
                <span>{described(version.effects)}</span>
                <span>{clock(seconds / version.effects.speed)}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
      <EffectsPanel startsUnfolded />
    </div>
  );
}
