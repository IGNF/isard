/**
 * The picking of what is under a point, without stalling the GPU: the engine draws its picking pass at once, its
 * answer is read on a later frame, when the GPU is done. For 'hoverfeature' (`HoverPick`) and for
 * `map.pick` (`pickOnce`).
 */

import type { Engine, PickResult } from '../generated/wasm/isard_webgpu.js';
import type { Layer } from '../layers/layers.ts';
import type { Point } from '../types.ts';

/** Frames a picking waits for its answer at most (usually one or two) */
const MAX_POLLS = 30;

/** Asks the engine every frame for the answer of picking `id`, without drawing: `done` gets it, or undefined if none
 * came in `MAX_POLLS` frames. Returns what stops asking */
const pollAnswer = (engine: () => Engine, id: number, done: (result: PickResult | undefined) => void): (() => void) => {
  let polls = 0;
  const next = () => {
    const result: PickResult | undefined = engine().pollPick(id);

    polls += 1;
    if (result || polls >= MAX_POLLS) done(result);
    else frame = requestAnimationFrame(next);
  };
  let frame = requestAnimationFrame(next);

  return () => cancelAnimationFrame(frame);
};

/** What the engine finds under a point (CSS pixels), within `radius` CSS pixels, in the layers of `only` if given;
 * undefined if it cannot pick, or no answer came in time */
export const pickOnce = (
  engine: () => Engine,
  point: Point,
  radius: number,
  only: Uint32Array | undefined,
): Promise<PickResult | undefined> => {
  const id = engine().requestPick(point[0], point[1], radius, only);

  if (!id) return Promise.resolve(undefined);

  return new Promise((resolve) => {
    pollAnswer(engine, id, resolve);
  });
};

/** What 'hoverfeature' looks for: within `radius` CSS pixels, in `layers` only if given */
export interface HoverPicking {
  radius?: number;
  layers?: readonly Layer[];
}

/** The hover picking of a map: one request in flight at most. The points given meanwhile wait for its answer, the
 * latest kept: replacing the request at every frame, a pointer that never stops would get no answer from a GPU slower
 * than a frame */
export class HoverPick {
  /** Stops waiting for the answer of the request in flight */
  private stop: (() => void) | undefined;
  /** What to ask once the request in flight is answered */
  private next: [point: Point, picking: HoverPicking] | undefined;

  /** `engine`: the map's engine of the moment; `asking`: called as a point is asked about, gives what takes the answer */
  constructor(
    private readonly engine: () => Engine,
    private readonly asking: () => (result: PickResult) => void,
  ) {}

  /** Asks the engine what is under the pointer; its answer, read without waiting for the GPU, comes on a later frame */
  request(point: Point, picking: HoverPicking): void {
    if (this.stop) {
      this.next = [point, picking];

      return;
    }

    const { radius = 0, layers } = picking;
    const only = layers && Uint32Array.from(layers.map((l) => l.id));
    const id = this.engine().requestPick(point[0], point[1], radius, only);

    // The engine that cannot pick gives none
    if (!id) return;

    const answer = this.asking();

    this.stop = pollAnswer(this.engine, id, (result) => {
      const { next } = this;

      this.cancel();
      if (next) this.request(...next);
      if (result) answer(result);
    });
  }

  /** Stops waiting for the answer and asks nothing more: the pointer gone, the engine lost or the map destroyed */
  cancel(): void {
    this.stop?.();
    this.stop = undefined;
    this.next = undefined;
  }
}
