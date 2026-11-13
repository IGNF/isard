/**
 * The map's quality: what it draws less of on a device that cannot keep up. Each level a ceiling on the pixels drawn
 * (the device's pixel ratio capped: a high-density screen draws four times the pixels of its CSS size), the sun's
 * shadows (the solid scene drawn twice more for them: the sun's map, the camera's depth), how far the 3D Tiles are
 * refined (their screen-space error multiplied: fewer, coarser tiles far away) and how far toward the horizon the
 * vector tiles go (a city's tiles there carry its whole detail over square kilometres, mostly above the screen's top
 * edge: Paris tilted 65° on a phone, 940 MB of a page against 720 without them, the view the same). 'auto' starts high
 * and steps down when the frames stay slow while the map moves.
 */

import type { Quality } from '../types.ts';

/** What a level draws */
export interface QualitySettings {
  /** The highest pixel ratio drawn */
  pixelRatio: number;
  /** The sun casts its shadows (its light and the night stay without) */
  shadows: boolean;
  /** Multiplies the 3D Tiles' screen-space error */
  errorScale: number;
  /** How far toward the horizon the vector tiles go, in distances of the screen center */
  reach: number;
  /** The most workers cutting the vector tiles, and decoding the 3D Tiles: each one its own heap, its decoded tiles,
   * its modules (a phone's page grows with them as the map moves) */
  workers: number;
  /** The decoded vector tiles the workers keep, all of them together, in megabytes of their heaps (a tile of a city's
   * middle some 5, of a village under 1) */
  cachedMegabytes: number;
}

export const QUALITY: Readonly<Record<Quality, QualitySettings>> = {
  high: {
    pixelRatio: Number.POSITIVE_INFINITY,
    shadows: true,
    errorScale: 1,
    reach: Number.POSITIVE_INFINITY,
    workers: 4,
    cachedMegabytes: 192,
  },
  medium: { pixelRatio: 1.5, shadows: true, errorScale: 1.5, reach: 3, workers: 2, cachedMegabytes: 64 },
  low: { pixelRatio: 1, shadows: false, errorScale: 2.5, reach: 3, workers: 1, cachedMegabytes: 32 },
};

/** Whether the page is on a touch screen (a phone, a tablet: its pointer coarse) */
export const touchScreen = (): boolean => typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;

/** What a level draws on this device: on a touch screen, the workers and their decoded tiles capped at `'medium'`'s,
 * whatever the level (iOS closes a page past about a gigabyte, its workers' heaps and WebAssembly memories included:
 * Paris tilted 65° over twelve moves, 4 workers held some 830 MB, `bun run perf phone`), its pixels and shadows kept */
export const qualitySettings = (level: Quality): QualitySettings => {
  const settings = QUALITY[level];

  if (!touchScreen()) return settings;

  return {
    ...settings,
    workers: Math.min(settings.workers, QUALITY.medium.workers),
    cachedMegabytes: Math.min(settings.cachedMegabytes, QUALITY.medium.cachedMegabytes),
  };
};

/** The level a map starts at: its option's ('auto' starts high) */
export const startLevel = (quality: Quality | 'auto' | undefined): Quality =>
  quality === 'auto' || quality === undefined ? 'high' : quality;

/** The level under each, for 'auto' */
const LOWER: Readonly<Record<Quality, Quality | undefined>> = { high: 'medium', medium: 'low', low: undefined };

/** A move measured before it is judged: `WINDOW` frames, or `WINDOW_MS` of them on a slow device (at least
 * `MIN_FRAMES`); a gap past `GAP_MS` between two frames is no move (the map was still) */
const WINDOW = 60;
const WINDOW_MS = 2000;
const MIN_FRAMES = 10;
const GAP_MS = 500;

/** The median interval between the frames of a move past which the map steps down (some 40 frames a second) */
const SLOW_MS = 25;
/** Under a cap (`targetFrameRate`), the median interval past which it steps down, in its frames' interval: as `SLOW_MS`
 * is to 60 frames a second */
const SLOW_BEATS = 1.5;

/** After a step down, the time the new level is given before it is judged */
const SETTLE_MS = 3000;

/**
 * 'auto': the intervals between the frames drawn while the map moves; once a window of them (`WINDOW`) has a median
 * past `SLOW_MS`, `step` is called with the level under the current one. It never steps up: at the display's rate a fast
 * frame tells nothing of what a finer level would cost
 */
export class QualityWatch {
  private readonly intervals: number[] = [];
  private last = 0;
  private settled = 0;

  constructor(
    private level: Quality,
    private readonly step: (level: Quality) => void,
  ) {}

  /** A frame drawn at `now` (ms), the map moving or not; `interval`: the least between two frames (`targetFrameRate`), 0
   * for none: a capped map is not stepped down for keeping to it */
  frame(now: number, moving: boolean, interval = 0): void {
    const gap = now - this.last;

    this.last = now;
    if (!moving || gap > GAP_MS || now < this.settled) return;
    this.intervals.push(gap);

    const spent = this.intervals.reduce((sum, i) => sum + i, 0);

    if (this.intervals.length < WINDOW && (spent < WINDOW_MS || this.intervals.length < MIN_FRAMES)) return;

    const sorted = [...this.intervals].sort((a, b) => a - b);
    const median = sorted[Math.floor(sorted.length / 2)] ?? 0;
    const lower = LOWER[this.level];

    this.intervals.length = 0;
    if (median <= Math.max(SLOW_MS, interval * SLOW_BEATS) || !lower) return;
    this.level = lower;
    this.settled = now + SETTLE_MS;
    this.step(lower);
  }
}
