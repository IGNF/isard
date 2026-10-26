/**
 * The street furniture of a vector map (`VectorTiles.lamps`): a street lamp made here as a glTF binary (no file to
 * download), its pole and its head flat-shaded, the head lit at night (`ModelLayer.setGlow` from `LAMP_HEAD` up).
 */

import { glb, revolve } from './trees.ts';

/** Colors of a street lamp (linear RGBA, as glTF's `baseColorFactor`): Paris's dark green cast iron */
const POLE: [number, number, number, number] = [0.04, 0.07, 0.05, 1];
const HEAD: [number, number, number, number] = [0.55, 0.52, 0.42, 1];

/** Metres from a lamp's foot to its head: the part lit at night */
export const LAMP_HEAD = 4.6;

/** A street lamp as a glTF binary, some 5 metres high: a thin pole, a lantern on top */
export const lampModel = (): Uint8Array<ArrayBuffer> => {
  const pole = revolve(
    [
      [0, 0.14],
      [0.6, 0.1],
      [LAMP_HEAD, 0.06],
    ],
    5,
  );
  const head = revolve(
    [
      [LAMP_HEAD, 0.12],
      [4.95, 0.32],
      [5.25, 0.26],
      [5.45, 0],
    ],
    6,
  );

  return glb([pole, head], [POLE, HEAD]);
};
