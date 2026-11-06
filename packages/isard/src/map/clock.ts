/**
 * The map's clock (`GeoMap.setTime`, `play`): the time the layers that follow it show (rasters by `{time}`, features
 * by their dates, the winds' hours, the sun), set by hand or running at a speed over a range. Running, it steps once a
 * frame of the page, and its watchers (the layers, the `'time'` event) are told of each step.
 */

import type { ClockOptions } from '../types.ts';

/** A time as the clock keeps it: milliseconds since 1970 */
export const timeOf = (time: Date | number): number => Number(time);

/** The map's clock */
export class Clock {
  #time: number;
  #speed = 1;
  #range: [number, number] | undefined;
  #loop = true;
  /** The page's frame asked for while it runs, 0 if none */
  #frame = 0;
  /** The page's time of the last step (ms) */
  #last = 0;
  readonly #watchers = new Set<(time: number) => void>();
  /** After each step, with the page's frame time: the map draws what changed in that frame */
  readonly #stepped: (now: number) => void;

  constructor(time: Date | number = Date.now(), stepped: (now: number) => void = () => {}) {
    this.#time = timeOf(time);
    this.#stepped = stepped;
  }

  /** The time (ms since 1970) */
  get time(): number {
    return this.#time;
  }

  /** Running */
  get playing(): boolean {
    return this.#frame !== 0;
  }

  /** What it runs over, its speed and whether it starts again at the end */
  get options(): Required<Omit<ClockOptions, 'range'>> & { range: [Date, Date] | undefined } {
    const range = this.#range;

    return { speed: this.#speed, loop: this.#loop, range: range && [new Date(range[0]), new Date(range[1])] };
  }

  /** Sets the time (within the range, when there is one) and tells the watchers */
  set(time: Date | number): void {
    const range = this.#range;
    const t = timeOf(time);

    this.#time = range ? Math.min(range[1], Math.max(range[0], t)) : t;
    this.tell();
  }

  /** Runs from the time it shows (from the range's start when it is past the range), the options given kept */
  play(options: ClockOptions = {}): void {
    this.configure(options);

    const range = this.#range;

    if (range && (this.#time < range[0] || this.#time >= range[1])) this.set(range[0]);
    if (this.playing) return;
    this.#last = performance.now();
    this.#frame = requestAnimationFrame((now) => this.step(now));
    this.tell();
  }

  /** Stops where it is */
  pause(): void {
    if (!this.playing) return;
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
    this.tell();
  }

  /** Its speed, range or looping, running or not */
  configure({ speed, range, loop }: ClockOptions): void {
    if (speed !== undefined) this.#speed = speed;
    if (range !== undefined) {
      const [start, end] = range.map(timeOf).sort((a, b) => a - b);

      this.#range = start !== undefined && end !== undefined ? [start, end] : undefined;
    }
    if (loop !== undefined) this.#loop = loop;
  }

  /** Tells `watcher` of each change of the time, and when it starts or stops running, until the end returned */
  watch(watcher: (time: number) => void): () => void {
    this.#watchers.add(watcher);

    return () => this.#watchers.delete(watcher);
  }

  /** Stops it for good (the map is destroyed) */
  stop(): void {
    this.#watchers.clear();
    this.pause();
  }

  private tell(): void {
    this.#watchers.forEach((watcher) => {
      watcher(this.#time);
    });
  }

  private step(now: number): void {
    const elapsed = (now - this.#last) * this.#speed;
    const range = this.#range;
    let next = this.#time + elapsed;

    this.#last = now;
    if (range && next >= range[1]) {
      if (!this.#loop) {
        // Stopped at the end: told once, as stopped
        this.#frame = 0;
        this.set(range[1]);
        this.#stepped(now);

        return;
      }
      next = range[0] + ((next - range[0]) % Math.max(1, range[1] - range[0]));
    }
    this.#frame = requestAnimationFrame((t) => this.step(t));
    this.set(next);
    this.#stepped(now);
  }
}
