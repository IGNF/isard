/**
 * The map's clock on the page (`GeoMap.setTime`, `play`): the map module's clock (`isard_map::time::clock`, which
 * holds the time, the speed, the range, the looping and the steps held), driven by the page's frames. This is the
 * glue: while the clock runs it asks for a frame, gives the clock the frames the map draws, and tells its watchers
 * (the layers, the `'time'` event) when the clock says the time changed or it started or stopped.
 */

import type { ClockOptions } from '../types.ts';
import { Clock as TimeClock } from '../wasm/isard_map.js';
import { mapModule } from './module.ts';

/** The map's clock */
export class Clock {
  readonly #clock: TimeClock;
  /** Its time and whether it runs as the module's clock last said: read on every layer's watch without a call */
  #time: number;
  #playing = false;
  /** The page's frame asked for while it runs, 0 if none */
  #frame = 0;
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
    mapModule();
    this.#clock = new TimeClock(Number(time));
    this.#time = this.#clock.time();
    this.#stepped = stepped;
    this.#due = due;
  }

  /** The time (ms since 1970) */
  get time(): number {
    return this.#time;
  }

  /** Running */
  get playing(): boolean {
    return this.#playing;
  }

  /** What it runs over, its speed and whether it starts again at the end */
  get options(): Required<Omit<ClockOptions, 'range' | 'steps'>> & {
    range: [Date, Date] | undefined;
    steps: Date[];
  } {
    const [start, end] = this.#clock.range();

    return {
      speed: this.#clock.speed(),
      loop: this.#clock.looping(),
      range: start === undefined || end === undefined ? undefined : [new Date(start), new Date(end)],
      steps: Array.from(this.#clock.steps(), (t) => new Date(t)),
      hold: this.#clock.hold(),
    };
  }

  /** Sets the time (within the range, when there is one) and tells the watchers */
  set(time: Date | number): void {
    this.#clock.set(Number(time));
    this.tell();
  }

  /** Runs from the time it shows (from the range's start when it is past the range), the options given kept */
  play(options: ClockOptions = {}): void {
    this.configure(options);

    const changed = this.#clock.play(performance.now());

    if (this.#frame === 0) this.#frame = requestAnimationFrame((now) => this.step(now));
    if (changed) this.tell();
  }

  /** Stops where it is */
  pause(): void {
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
    if (this.#clock.pause()) this.tell();
  }

  /** Its speed, range or looping, running or not */
  configure({ speed, range, loop, steps, hold }: ClockOptions): void {
    this.#clock.configure(
      speed,
      range && Float64Array.from(range, Number),
      loop,
      steps && Float64Array.from(steps, Number),
      hold,
    );
  }

  /** Tells `watcher` of each change of the time, and when it starts or stops running, until the end returned */
  watch(watcher: (time: number) => void): () => void {
    this.#watchers.add(watcher);

    return () => this.#watchers.delete(watcher);
  }

  /** Stops it for good (the map is destroyed): its watchers forgotten, the module's clock freed */
  stop(): void {
    this.#watchers.clear();
    this.pause();
    this.#clock.free();
  }

  private tell(): void {
    const time = this.#clock.time();

    this.#time = time;
    this.#playing = this.#clock.playing();
    this.#watchers.forEach((watcher) => {
      watcher(time);
    });
  }

  /** A frame of the page: given to the clock if the map draws in it (off the map's beat, the time runs on from the
   * last frame given, told in the next one drawn) */
  private step(now: number): void {
    if (!this.#due(now)) {
      this.#frame = requestAnimationFrame((t) => this.step(t));

      return;
    }

    const changed = this.#clock.advance(now);

    this.#frame = this.#clock.playing() ? requestAnimationFrame((t) => this.step(t)) : 0;
    if (!changed) return;
    this.tell();
    this.#stepped(now);
  }
}
