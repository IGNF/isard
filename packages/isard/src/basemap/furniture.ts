/**
 * The street furniture of a vector map (`VectorTiles.lamps`, `VectorTiles.furniture`), each made here as a glTF binary
 * (no file to download), flat-shaded: a street lamp (its head lit at night: `ModelLayer.setGlow` from `LAMP_HEAD` up),
 * a bus shelter, a waste basket, a post box, a Wallace fountain, bicycle racks, a bench.
 */

import { box, type Color, glb, join, revolve } from './meshes.ts';

/** Colors of a street lamp (linear RGBA, as glTF's `baseColorFactor`): Paris's dark green cast iron */
const POLE: Color = [0.04, 0.07, 0.05, 1];
const HEAD: Color = [0.55, 0.52, 0.42, 1];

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

/** Colors of the street furniture (linear RGBA): Paris's dark green cast iron, steel, wood, glass, La Poste's yellow */
const GREEN: Color = [0.03, 0.08, 0.05, 1];
const STEEL: Color = [0.32, 0.33, 0.34, 1];
const WOOD: Color = [0.36, 0.2, 0.09, 1];
const GLASS: Color = [0.55, 0.7, 0.75, 0.35];
const POSTER: Color = [0.85, 0.82, 0.72, 1];
const YELLOW: Color = [0.95, 0.7, 0.02, 1];

/** A bus shelter, 3.6 metres wide, 2.5 high: a back and two sides of glass in a steel frame, a roof, an advert at one
 * end; open toward the street (its front) */
export const shelterModel = (): Uint8Array<ArrayBuffer> => {
  const [w, d, h] = [1.8, 0.7, 2.5];
  const frame = join(
    box(-w, 0, -d, -w + 0.08, h, -d + 0.08),
    box(w - 0.08, 0, -d, w, h, -d + 0.08),
    box(-w, 0, d - 0.08, -w + 0.08, h, d),
    box(w - 0.08, 0, d - 0.08, w, h, d),
    box(-w - 0.1, h, -d - 0.1, w + 0.1, h + 0.12, d + 0.25),
  );
  const glass = join(box(-w, 0.15, -d, w, h - 0.1, -d + 0.03), box(-w, 0.15, -d, -w + 0.03, h - 0.1, d - 0.1));
  const advert = box(w - 0.12, 0.3, -d + 0.1, w - 0.04, 2.1, d - 0.1);
  const seat = box(-0.9, 0.42, -d + 0.05, 0.9, 0.48, -d + 0.4);

  return glb([frame, glass, advert, seat], [STEEL, GLASS, POSTER, STEEL]);
};

/** A waste basket of Paris, about a metre high: a green hoop on a post */
export const binModel = (): Uint8Array<ArrayBuffer> => {
  const post = box(-0.04, 0, -0.32, 0.04, 1.05, -0.24);
  const hoop = revolve(
    [
      [0.35, 0],
      [0.38, 0.2],
      [0.95, 0.24],
      [0.98, 0.25],
    ],
    8,
  );

  return glb([post, hoop], [GREEN, GREEN]);
};

/** A post box of La Poste, 1.3 metres high: a yellow box on a foot */
export const postboxModel = (): Uint8Array<ArrayBuffer> =>
  glb([box(-0.08, 0, -0.08, 0.08, 0.6, 0.08), box(-0.25, 0.6, -0.18, 0.25, 1.3, 0.18)], [STEEL, YELLOW]);

/** A Wallace fountain, 2.7 metres high: a base, a column (its four caryatids), a dome, all dark green cast iron */
export const fountainModel = (): Uint8Array<ArrayBuffer> =>
  glb(
    [
      revolve(
        [
          [0, 0.42],
          [0.35, 0.36],
          [0.5, 0.22],
          [1.9, 0.22],
          [2.05, 0.38],
          [2.3, 0.34],
          [2.55, 0.18],
          [2.75, 0],
        ],
        8,
      ),
    ],
    [GREEN],
  );

/** Bicycle racks: three steel hoops a metre apart, 0.8 metres high, across the front */
export const rackModel = (): Uint8Array<ArrayBuffer> =>
  glb(
    [
      join(
        ...[-1, 0, 1].flatMap((k) => [
          box(k - 0.03, 0, -0.38, k + 0.03, 0.8, -0.32),
          box(k - 0.03, 0, 0.32, k + 0.03, 0.8, 0.38),
          box(k - 0.03, 0.74, -0.38, k + 0.03, 0.8, 0.38),
        ]),
      ),
    ],
    [STEEL],
  );

/** A bench, 1.8 metres wide: a wooden seat and back on dark green feet, facing its front */
export const benchModel = (): Uint8Array<ArrayBuffer> => {
  const feet = join(box(-0.85, 0, -0.25, -0.75, 0.45, 0.2), box(0.75, 0, -0.25, 0.85, 0.45, 0.2));
  const wood = join(box(-0.9, 0.42, -0.25, 0.9, 0.48, 0.22), box(-0.9, 0.5, -0.3, 0.9, 0.85, -0.25));

  return glb([feet, wood], [GREEN, WOOD]);
};

/** The kinds of furniture placed by the workers, in the order of their numbers (`PLACED_KIND`) */
export const FURNITURE = ['shelter', 'bin', 'postbox', 'fountain', 'rack', 'bench'] as const;

/** The model of each kind of furniture */
export const FURNITURE_MODELS: Readonly<Record<(typeof FURNITURE)[number], () => Uint8Array<ArrayBuffer>>> = {
  shelter: shelterModel,
  bin: binModel,
  postbox: postboxModel,
  fountain: fountainModel,
  rack: rackModel,
  bench: benchModel,
};
