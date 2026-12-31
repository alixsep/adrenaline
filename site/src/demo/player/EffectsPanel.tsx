import { type ReactNode, useState } from "react";

import { Icon } from "../../widgets/Icon";
import {
  type Effects,
  effectsOf,
  frequencies,
  hertz,
  lengths,
  percent,
  PRESETS,
  presetOf,
  type Room,
  rounded,
  semitones,
  speeds,
  withPitch,
  withSpeed,
} from "../../player/effects";
import { usePlayback, usePlayer } from "../../player/Stage";
import styles from "./EffectsPanel.module.css";
import { RangeSlider, Slider } from "../../widgets/Slider";
import { Tooltip } from "../../widgets/Tooltip";

const HIGHEST_PITCH = 12;

function Setting({ label, shown, isChanged, children }: SettingProps) {
  return (
    <div className={styles.setting}>
      <span>{label}</span>
      <span className={isChanged ? styles.changed : styles.shown}>{shown}</span>
      {children}
    </div>
  );
}

interface SettingProps {
  label: string;
  shown: string;
  isChanged: boolean;
  children: ReactNode;
}

function frequencyAt(place: number): number {
  const frequency = frequencies.valueAt(place);
  return rounded(frequency, 10 ** (1 - Math.floor(Math.log10(frequency))));
}

export function EffectsPanel({ startsUnfolded = false }: { startsUnfolded?: boolean }) {
  const [isUnfolded, setUnfolded] = useState(startsUnfolded);
  const player = usePlayer();
  const { effects } = usePlayback();
  const { speed, pitch, isLinked, room } = effects;
  const use = (changed: Effects) => player.change({ effects: changed });
  const furnish = (change: Partial<Room>) => use({ ...effects, room: { ...room, ...change } });
  const speedShown = `${speed.toFixed(2)}×`;
  const link = isLinked ? "Pitch follows speed" : "Let pitch follow speed";
  const cuts = `${hertz(room.lowCut)} – ${hertz(room.highCut)}`;
  return (
    <div className={styles.panel} role="group" aria-label="Speed, pitch and reverb">
      <div className={styles.presets}>
        {PRESETS.map((preset) => (
          <button
            key={preset}
            type="button"
            aria-pressed={preset === presetOf(effects)}
            onClick={() => use(effectsOf(preset, room))}
          >
            {preset}
          </button>
        ))}
      </div>
      <div className={styles.linked}>
        <Setting label="Speed" shown={speedShown} isChanged={speed !== 1}>
          <Slider
            label="Speed"
            rest={0.5}
            value={speeds.placeOf(speed)}
            shown={speedShown}
            onMove={(place) => use(withSpeed(effects, rounded(speeds.valueAt(place), 100)))}
          />
        </Setting>
        <Setting label="Pitch" shown={semitones(pitch)} isChanged={pitch !== 0}>
          <Slider
            label="Pitch"
            rest={0.5}
            value={pitch / HIGHEST_PITCH / 2 + 0.5}
            shown={semitones(pitch)}
            onMove={(place) => use(withPitch(effects, rounded((2 * place - 1) * HIGHEST_PITCH, 10)))}
          />
        </Setting>
        <button
          type="button"
          className={styles.link}
          aria-label="Pitch follows speed"
          aria-pressed={isLinked}
          onClick={() => use(withSpeed({ ...effects, isLinked: !isLinked }, speed))}
        >
          <Icon name={isLinked ? "linked" : "unlinked"} size={16} />
          <Tooltip text={link} className={styles.hint} />
        </button>
      </div>
      <Setting label="Reverb" shown={room.amount > 0 ? percent(room.amount) : "Off"} isChanged={room.amount > 0}>
        <Slider
          label="Reverb"
          value={room.amount}
          shown={percent(room.amount)}
          onMove={(place) => furnish({ amount: rounded(place, 100) })}
        />
      </Setting>
      {isUnfolded && (
        <>
          <Setting label="Length" shown={`${room.seconds.toFixed(1)} seconds`} isChanged>
            <Slider
              label="Length"
              value={lengths.placeOf(room.seconds)}
              shown={`${room.seconds.toFixed(1)} seconds`}
              onMove={(place) => furnish({ seconds: rounded(lengths.valueAt(place), 10) })}
            />
          </Setting>
          <Setting label="Room size" shown={percent(room.size)} isChanged={room.size > 0}>
            <Slider
              label="Room size"
              value={room.size}
              shown={percent(room.size)}
              onMove={(place) => furnish({ size: rounded(place, 100) })}
            />
          </Setting>
          <Setting label="Frequencies" shown={cuts} isChanged>
            <RangeSlider
              low={frequencies.placeOf(room.lowCut)}
              high={frequencies.placeOf(room.highCut)}
              shown={cuts}
              onLowMove={(place) => furnish({ lowCut: frequencyAt(place) })}
              onHighMove={(place) => furnish({ highCut: frequencyAt(place) })}
            />
          </Setting>
        </>
      )}
      <button
        type="button"
        className={styles.more}
        aria-expanded={isUnfolded}
        onClick={() => setUnfolded(!isUnfolded)}
      >
        <Icon name={isUnfolded ? "fold" : "unfold"} size={14} />
        Advanced
      </button>
    </div>
  );
}
