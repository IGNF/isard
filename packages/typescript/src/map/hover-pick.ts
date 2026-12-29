/**
 * The picking of what is under a point, without stalling the GPU: the engine draws its picking pass at once, its
 * answer is read on a later frame, when the GPU is done. For 'hoverfeature' (the latest request only) and for
 * `map.pick` (`pickOnce`).
 */

import type { Layer } from '../layers/layers.ts';
import type { Point } from '../types.ts';
import type { Engine, PickResult } from '../wasm/isard_webgpu.js';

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

/** The hover picking of a map: one request in flight at most, the latest */
export class HoverPick {
  /** Stops waiting for the answer of the request in flight */
  private stop: () => void = () => undefined;

  /** `engine`: the map's engine of the moment; `answer`: called with what the engine found */
  constructor(
    private readonly engine: () => Engine,
    private readonly answer: (result: PickResult) => void,
  ) {}

  /** Asks the engine what is under the pointer; its answer, read without waiting for the GPU, comes on a later frame */
  request(point: Point, { radius = 0, layers }: HoverPicking): void {
    const only = layers && Uint32Array.from(layers.map((l) => l.id));
    const id = this.engine().requestPick(point[0], point[1], radius, only);

    // A new request replaces the one awaited; the engine that cannot pick gives none
    this.cancel();
    if (!id) return;
    this.stop = pollAnswer(this.engine, id, (result) => {
      if (result) this.answer(result);
    });
  }

  /** Stops waiting for the answer: another request, the pointer gone, the engine lost or the map destroyed */
  cancel(): void {
    this.stop();
    this.stop = () => undefined;
  }
}
