/**
 * The map's clock (`GeoMap.setTime`, `play`): the time the layers that follow it show (rasters by `{time}`, features
 * by their dates, the winds' hours, the sun), set by hand or running at a speed over a range. Running, it steps once a
 * frame of the page, and its watchers (the layers, the `'time'` event) are told of each step; or, given its steps (a
 * series of irregular dates), from one to the next, each held a while.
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
  /** The times it steps through, sorted; none running at its speed */
  #steps: number[] = [];
  #hold = 1500;
  /** Its range set from its steps (let go of with them), not given */
  #rangeOfSteps = false;
  /** The page's time the step shown was reached (ms) */
  #reached = 0;
  /** The page's frame asked for while it runs, 0 if none */
  #frame = 0;
  /** The page's time of the last step (ms) */
  #last = 0;
  readonly #watchers = new Set<(time: number) => void>();
  /** After each step, with the page's frame time: the map draws what changed in that frame */
  readonly #stepped: (now: number) => void;
  /** Whether the map draws in the page's frame `now` (`targetFrameRate`): the clock steps in those only */
  readonly #due: (now: number) => boolean;

  constructor(
    time: Date | number = Date.now(),
    stepped: (now: number) => void = () => {},
    due: (now: number) => boolean = () => true,
  ) {
    this.#time = timeOf(time);
    this.#stepped = stepped;
    this.#due = due;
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
  get options(): Required<Omit<ClockOptions, 'range' | 'steps'>> & {
    range: [Date, Date] | undefined;
    steps: Date[];
  } {
    const range = this.#range;

    return {
      speed: this.#speed,
      loop: this.#loop,
      range: range && [new Date(range[0]), new Date(range[1])],
      steps: this.#steps.map((t) => new Date(t)),
      hold: this.#hold,
    };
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
    this.#reached = this.#last;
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
  configure({ speed, range, loop, steps, hold }: ClockOptions): void {
    if (speed !== undefined) this.#speed = speed;
    if (steps !== undefined) {
      this.#steps = steps.map(timeOf).sort((a, b) => a - b);

      const [first] = this.#steps;
      const last = this.#steps.at(-1);

      // From the first to the last unless a range is given; none again once the steps that set it are gone
      if (range === undefined && first !== undefined && last !== undefined) {
        this.#range = [first, last];
        this.#rangeOfSteps = true;
      } else if (range === undefined && this.#rangeOfSteps) {
        this.#range = undefined;
        this.#rangeOfSteps = false;
      }
    }
    if (range !== undefined) {
      const [start, end] = range.map(timeOf).sort((a, b) => a - b);

      this.#range = start !== undefined && end !== undefined ? [start, end] : undefined;
      this.#rangeOfSteps = false;
    }
    if (loop !== undefined) this.#loop = loop;
    if (hold !== undefined && hold > 0) this.#hold = hold;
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
    // Off the map's beat: the time runs on from the last step, told in the next frame drawn
    if (!this.#due(now)) {
      this.#frame = requestAnimationFrame((t) => this.step(t));

      return;
    }
    if (this.#steps.length > 0) {
      this.stepThrough(now);

      return;
    }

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

  /** A frame given steps: the next step once the one shown has been held long enough, the first again past the last
   * (stopped there without looping) */
  private stepThrough(now: number): void {
    this.#last = now;
    if (now - this.#reached < this.#hold) {
      this.#frame = requestAnimationFrame((t) => this.step(t));

      return;
    }

    // The steps within the range, when one narrower is given: past its end, its first again
    const range = this.#range;
    const steps = range ? this.#steps.filter((t) => t >= range[0] && t <= range[1]) : this.#steps;
    const next = steps.find((t) => t > this.#time);

    if (next === undefined && !this.#loop) {
      this.#frame = 0;
      this.tell();
      this.#stepped(now);

      return;
    }
    this.#reached = now;
    this.#frame = requestAnimationFrame((t) => this.step(t));
    this.set(next ?? steps[0] ?? this.#time);
    this.#stepped(now);
  }
}
