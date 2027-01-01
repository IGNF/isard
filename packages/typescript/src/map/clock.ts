/**
 * The map's clock on the page (`GeoMap.setTime`, `play`): the map module's clock (`MapModel`, which holds the time, the
 * speed, the range, the looping and the steps held), driven by the page's frames. This is the glue: while the clock
 * runs it asks for a frame and gives the clock the frames the map draws; it tells its watchers (the layers, the
 * `'time'` event) when the map says the time changed or the clock started or stopped (`tell`).
 */

import type { MapModel } from '../generated/wasm/isard_map.js';

/** The map's clock */
export class Clock {
  readonly #model: MapModel;
  /** Its time and whether it runs as the map last said: read on every layer's watch without a call */
  #time: number;
  #playing = false;
  /** The page's frame asked for while it runs, 0 if none */
  #frame = 0;
  readonly #watchers = new Set<(time: number) => void>();
  /** What a frame's step changed (`MapModel.advance`'s answer), told by the map */
  readonly #changed: (changes: number) => void;
  /** After each step, with the page's frame time: the map draws what changed in that frame */
  readonly #stepped: (now: number) => void;
  /** Whether the map draws in the page's frame `now` (`targetFrameRate`): the clock steps in those only */
  readonly #due: (now: number) => boolean;

  constructor(
    model: MapModel,
    changed: (changes: number) => void,
    stepped: (now: number) => void,
    due: (now: number) => boolean,
  ) {
    this.#model = model;
    this.#time = model.timeMs();
    this.#changed = changed;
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

  /** Tells `watcher` of each change of the time, and when it starts or stops running, until the end returned */
  watch(watcher: (time: number) => void): () => void {
    this.#watchers.add(watcher);

    return () => this.#watchers.delete(watcher);
  }

  /** The time changed, or the clock started or stopped: a frame asked for while it runs, the watchers told */
  tell(): void {
    const time = this.#model.timeMs();

    this.#time = time;
    this.#playing = this.#model.playing();
    if (this.#playing && this.#frame === 0) this.#frame = requestAnimationFrame((now) => this.step(now));
    if (!this.#playing) this.cancelFrame();
    this.#watchers.forEach((watcher) => {
      watcher(time);
    });
  }

  /** Stops it for good (the map is destroyed): its watchers forgotten, no frame asked for */
  stop(): void {
    this.#watchers.clear();
    this.cancelFrame();
  }

  private cancelFrame(): void {
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
  }

  /** A frame of the page: given to the clock if the map draws in it (off the map's beat, the time runs on from the
   * last frame given, told in the next one drawn) */
  private step(now: number): void {
    if (!this.#due(now)) {
      this.#frame = requestAnimationFrame((t) => this.step(t));

      return;
    }

    this.#frame = 0;

    const changes = this.#model.advance(now);

    if (changes === 0) {
      if (this.#model.playing()) this.#frame = requestAnimationFrame((t) => this.step(t));

      return;
    }
    this.#changed(changes);
    this.#stepped(now);
  }
}
