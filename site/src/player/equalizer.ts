export interface Band {
  frequency: number;
  gain: number;
}

export const WIDTH = 1;
export const MOST_GAIN = 12;
export const LOWEST = 30;
export const HIGHEST = 16_000;
const SAMPLE_RATE = 48_000;

export type Curve = "Flat" | "Warm" | "Bright";

const FREQUENCIES = [60, 180, 600, 2400, 9000] as const;
const GAINS: Record<Curve, readonly [number, number, number, number, number]> = {
  Flat: [0, 0, 0, 0, 0],
  Warm: [6.5, 3, -1.5, -2, -4],
  Bright: [-2, -3, 0, 3.5, 7],
};
export const CURVES = Object.keys(GAINS) as Curve[];

export function bandsOf(curve: Curve): Band[] {
  return FREQUENCIES.map((frequency, index) => ({ frequency, gain: GAINS[curve][index] ?? 0 }));
}

/** The gain of one peaking filter in decibels, after the Audio EQ Cookbook that browsers use as well. */
function gainAt(frequency: number, band: Band): number {
  const amplitude = 10 ** (band.gain / 40);
  const centre = (2 * Math.PI * band.frequency) / SAMPLE_RATE;
  const alpha = Math.sin(centre) / (2 * WIDTH);
  const angle = (2 * Math.PI * frequency) / SAMPLE_RATE;
  const power = (edge: number) => {
    const real = 1 + edge - 2 * Math.cos(centre) * Math.cos(angle) + (1 - edge) * Math.cos(2 * angle);
    const imaginary = 2 * Math.cos(centre) * Math.sin(angle) - (1 - edge) * Math.sin(2 * angle);
    return real * real + imaginary * imaginary;
  };
  return 10 * Math.log10(power(alpha * amplitude) / power(alpha / amplitude));
}

export function responseAt(frequency: number, bands: readonly Band[]): number {
  return bands.reduce((sum, band) => sum + gainAt(frequency, band), 0);
}
