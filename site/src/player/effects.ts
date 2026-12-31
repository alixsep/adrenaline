export interface Room {
  amount: number;
  seconds: number;
  size: number;
  lowCut: number;
  highCut: number;
}

export interface Effects {
  speed: number;
  /** In semitones. */
  pitch: number;
  isLinked: boolean;
  room: Room;
}

export type Preset = "Normal" | "Slowed + reverb" | "Nightcore";
export const PRESETS: readonly Preset[] = ["Normal", "Slowed + reverb", "Nightcore"];

const SPEEDS: Record<Preset, number> = { Normal: 1, "Slowed + reverb": 0.84, Nightcore: 1.25 };
const PLAIN_ROOM: Room = { amount: 0, seconds: 2.7, size: 0.5, lowCut: 250, highCut: 20_000 };
const OCTAVE = 12;

/** Every part of a slider multiplies by as much, so that half as fast lies as far from the middle as twice as fast. */
class Scale {
  constructor(
    private readonly lowest: number,
    private readonly highest: number,
  ) {}

  valueAt(place: number): number {
    return this.lowest * (this.highest / this.lowest) ** place;
  }

  placeOf(value: number): number {
    return Math.log(value / this.lowest) / Math.log(this.highest / this.lowest);
  }
}

export const speeds = new Scale(0.5, 2);
export const lengths = new Scale(0.5, 12);
export const frequencies = new Scale(20, 20_000);

export function rounded(value: number, parts: number): number {
  return Math.round(value * parts) / parts;
}

export function withSpeed(effects: Effects, speed: number): Effects {
  const pitch = effects.isLinked ? OCTAVE * Math.log2(speed) : effects.pitch;
  return { ...effects, speed, pitch };
}

export function withPitch(effects: Effects, pitch: number): Effects {
  return { ...effects, pitch, speed: effects.isLinked ? 2 ** (pitch / OCTAVE) : effects.speed };
}

function roomOf(preset: Preset, current: Room): Room {
  return preset === "Slowed + reverb"
    ? { ...PLAIN_ROOM, amount: 0.15, highCut: 5_000 }
    : { ...current, amount: 0 };
}

export function effectsOf(preset: Preset, room: Room = PLAIN_ROOM): Effects {
  const plain = { speed: 1, pitch: 0, isLinked: true, room: roomOf(preset, room) };
  return withSpeed(plain, SPEEDS[preset]);
}

export function presetOf({ speed, pitch, room }: Effects): Preset | undefined {
  return PRESETS.find((name) => {
    const preset = effectsOf(name, room);
    const isSameRoom = (Object.keys(room) as (keyof Room)[]).every((key) => room[key] === preset.room[key]);
    return speed === preset.speed && pitch === preset.pitch && isSameRoom;
  });
}

export function isHeard({ speed, pitch, room }: Effects): boolean {
  return speed !== 1 || pitch !== 0 || room.amount > 0;
}

export function summaryOf(effects: Effects): string {
  const { speed, pitch, room } = effects;
  const change =
    presetOf(effects) === "Nightcore"
      ? "Nightcore"
      : speed !== 1
        ? speed < 1
          ? "Slowed"
          : "Sped up"
        : pitch !== 0
          ? pitch < 0
            ? "Pitched down"
            : "Pitched up"
          : undefined;
  if (!change) {
    return "Reverb";
  }
  return room.amount > 0 ? `${change} + reverb` : change;
}

export function semitones(pitch: number): string {
  const steps = rounded(Math.abs(pitch), 10);
  const sign = steps === 0 ? "" : pitch < 0 ? "−" : "+";
  return `${sign}${steps.toFixed(1)} semitones`;
}

export function percent(part: number): string {
  return `${Math.round(part * 100)}%`;
}

export function hertz(frequency: number): string {
  return frequency < 1000 ? `${Math.round(frequency)} Hz` : `${rounded(frequency / 1000, 10)} kHz`;
}
