type Rgb = readonly [number, number, number];

const BAYER = [
  [0, 32, 8, 40, 2, 34, 10, 42],
  [48, 16, 56, 24, 50, 18, 58, 26],
  [12, 44, 4, 36, 14, 46, 6, 38],
  [60, 28, 52, 20, 62, 30, 54, 22],
  [3, 35, 11, 43, 1, 33, 9, 41],
  [51, 19, 59, 27, 49, 17, 57, 25],
  [15, 47, 7, 39, 13, 45, 5, 37],
  [63, 31, 55, 23, 61, 29, 53, 21],
].flat();
const WHITE: Rgb = [255, 255, 255];
const INK: Rgb = [12, 12, 13];
const BACKGROUND: Rgb = [10, 10, 11];
const SECONDS_TO_TURN = 0.8;
const SPREAD = 0.6;
/** Paused, it drifts on slowly. */
const RESTING = 0.12;
const NEARLY = 0.01;

interface Ground {
  plain: number;
  light: number;
  shade: number;
}

function rgbOf(hex: string): Rgb {
  const value = Number.parseInt(hex.slice(1), 16);
  return [value >> 16, (value >> 8) & 255, value & 255];
}

function packed([red, green, blue]: Rgb): number {
  return ((255 << 24) | (blue << 16) | (green << 8) | red) >>> 0;
}

function tinted(ground: Rgb, tint: Rgb, alpha: number): number {
  const mix = (from: number, to: number) => Math.round(from + (to - from) * alpha);
  return packed([
    mix(ground[0], tint[0]),
    mix(ground[1], tint[1]),
    mix(ground[2], tint[2]),
  ]);
}

function groundOf(colour: Rgb): Ground {
  return {
    plain: packed(colour),
    light: tinted(colour, WHITE, 62 / 255),
    shade: tinted(colour, INK, 34 / 255),
  };
}

/** The texture of the app's player, from `src/app/player/texture/scene.rs`. Every canvas of a player shows the same one. */
export class Scene {
  private time = 7;
  private energy = 1;
  private loudness = 0;
  private before: Ground;
  private now: Ground;
  /** How far the new colour has come, dot by dot. */
  private sweep: number;

  constructor(
    private colour: string,
    arrives: boolean,
  ) {
    this.now = groundOf(rgbOf(colour));
    this.before = arrives ? { ...groundOf(BACKGROUND), light: packed(BACKGROUND) } : this.now;
    this.sweep = arrives ? 0 : 1;
  }

  get isResting(): boolean {
    return this.sweep >= 1 && this.energy < RESTING + NEARLY;
  }

  turn(colour: string): void {
    if (colour !== this.colour) {
      this.colour = colour;
      this.before = this.now;
      this.now = groundOf(rgbOf(colour));
      this.sweep = 0;
    }
  }

  advance(seconds: number, loudness: number, isPlaying: boolean): void {
    this.sweep = Math.min(1, this.sweep + seconds / SECONDS_TO_TURN);
    this.energy += ((isPlaying ? 1 : RESTING) - this.energy) * 0.08;
    this.loudness += (loudness - this.loudness) * 0.3;
    if (Number.isFinite(seconds)) {
      this.time += seconds * this.energy * (0.55 + 1.6 * this.loudness);
    }
  }

  draw(pixels: Uint32Array, columns: number, rows: number): void {
    const { time, loudness, before, now } = this;
    const reach = this.sweep * (1 + SPREAD);
    for (let y = 0; y < rows; y += 1) {
      const drift = Math.sin(y * 0.09 + time * 0.7) * 9;
      const swell = loudness * (y / rows - 0.25) * 0.9;
      for (let x = 0; x < columns; x += 1) {
        const bent = y + Math.sin(x * 0.043 - time * 0.5) * 7;
        const flow =
          Math.sin((x + drift) * 0.052 + time * 0.6) +
          Math.sin(bent * 0.15 - time * 0.45) +
          Math.sin((x * 0.6 + bent * 1.7) * 0.05 + time * 0.3);
        const value = flow / 3 + swell;
        const order = (BAYER[(y % 8) * 8 + (x % 8)] ?? 0) / 64;
        const threshold = 0.12 + order * 0.9;
        const ground = reach - (x / columns) * SPREAD > order ? now : before;
        pixels[y * columns + x] =
          value > threshold ? ground.light : -value > threshold ? ground.shade : ground.plain;
      }
    }
  }
}
