import { Scene } from "../dither/scene";
import { type Effects, effectsOf, type Preset } from "./effects";
import { type Band, bandsOf } from "./equalizer";
import { indexOf, type Song, songAt, songs } from "./songs";

export type Order = "In order" | "Shuffle" | "Repeat everything" | "Repeat this song";
const ORDERS: readonly Order[] = ["In order", "Shuffle", "Repeat everything", "Repeat this song"];

export interface Playback {
  song: number;
  isPlaying: boolean;
  order: Order;
  volume: number;
  effects: Effects;
  bands: readonly Band[];
  /** Chosen in the settings, instead of the colour of the cover. */
  tint?: string | undefined;
}

export interface Start {
  song: string;
  seconds: number;
  preset?: Preset;
  order?: Order;
  /** Whether its colour comes dot by dot when it is first seen. */
  arrives?: boolean;
}

const RESTING_FRAME = 0.25;
const RUSH = { seconds: 3, speed: 9 };

/** Plays in silence: time passes and everything moves with the loudness of the real songs. */
export class Player {
  readonly scene: Scene;
  time: number;
  private playback: Playback;
  private rushLeft = 0;
  private rested = 0;
  private readonly listeners = new Set<() => void>();
  private readonly painters = new Set<() => void>();

  constructor({ song, seconds, preset = "Normal", order = "In order", arrives = true }: Start) {
    const index = indexOf(song);
    this.time = seconds;
    this.scene = new Scene(songAt(index).colour, arrives);
    this.playback = {
      song: index,
      isPlaying: true,
      order,
      volume: 0.8,
      effects: effectsOf(preset),
      bands: bandsOf("Warm"),
    };
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  readonly now = (): Playback => this.playback;
  readonly seconds = (): number => Math.floor(this.time);

  get song(): Song {
    return songAt(this.playback.song);
  }

  get colour(): string {
    return this.playback.tint ?? this.song.colour;
  }

  readonly onPaint = (painter: () => void): (() => void) => {
    this.painters.add(painter);
    painter();
    return () => this.painters.delete(painter);
  };

  change(change: Partial<Playback>): void {
    this.playback = { ...this.playback, ...change };
    this.tell();
  }

  play(song: number): void {
    this.time = 0;
    this.change({ song, isPlaying: true });
    this.scene.turn(this.colour);
  }

  paintIn(tint: string | undefined): void {
    this.change({ tint });
    this.scene.turn(this.colour);
  }

  toggle(): void {
    this.change({ isPlaying: !this.playback.isPlaying });
  }

  skip(by: 1 | -1): void {
    const { song, order } = this.playback;
    const step = order === "Shuffle" ? 1 + Math.floor(Math.random() * (songs.length - 1)) : by;
    this.play((song + step + songs.length) % songs.length);
  }

  changeOrder(): void {
    const next = (ORDERS.indexOf(this.playback.order) + 1) % ORDERS.length;
    this.change({ order: ORDERS[next] ?? "In order" });
  }

  /** The next song, and for a moment everything moves as if there was too much of it in the blood. */
  rush(): void {
    this.skip(1);
    this.rushLeft = RUSH.seconds;
  }

  seek(seconds: number): void {
    this.time = Math.min(Math.max(0, seconds), this.song.seconds - 0.1);
    this.tell();
  }

  /** Lets `seconds` pass. Nobody calls this for a player out of sight. */
  pass(seconds: number, isStill: boolean): void {
    const { isPlaying, effects, order } = this.playback;
    const before = this.seconds();
    const pace = effects.speed * (this.rushLeft > 0 ? RUSH.speed : 1);
    this.rushLeft -= seconds;
    if (isPlaying) {
      this.time += seconds * effects.speed;
    }
    if (this.time >= this.song.seconds && order === "Repeat this song") {
      this.time = 0;
    } else if (this.time >= this.song.seconds) {
      this.skip(1);
    }
    this.rested += seconds;
    const isResting = !this.playback.isPlaying && this.scene.isResting;
    if (!isResting || (!isStill && this.rested >= RESTING_FRAME)) {
      this.scene.advance(isStill ? Infinity : this.rested, isStill ? 0 : this.loudness() * pace, isPlaying && !isStill);
      this.rested = 0;
      this.paint();
    }
    if (this.seconds() !== before) {
      this.tell();
    }
  }

  private loudness(): number {
    const { levels, seconds } = this.song;
    return this.playback.isPlaying ? (levels[Math.floor((this.time / seconds) * levels.length)] ?? 0) : 0;
  }

  private tell(): void {
    this.paint();
    for (const listener of this.listeners) {
      listener();
    }
  }

  private paint(): void {
    for (const painter of this.painters) {
      painter();
    }
  }
}
