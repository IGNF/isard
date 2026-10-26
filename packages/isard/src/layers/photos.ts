/**
 * A photo standing where it was taken (a street-level photo: Panoramax's, a phone's), facing the way it looked, over
 * the 3D map: a flat photo on a frame across its field of view, a 360° photo (equirectangular) on a band curved round
 * its camera, each pixel where the camera saw it. Seen from where it was taken, it lies over the buildings it shows.
 */

import { withHeaders } from '../engine/requests.ts';
import type { LonLat } from '../types.ts';
import { bounds, glbOf } from '../util/gltf.ts';
import type { Layer, ModelLayer, ModelOptions } from './layers.ts';

/** The options of `GeoMap.addPhoto` */
export interface PhotoOptions {
  /** The image (JPEG or PNG); or its bytes (`data`) */
  url?: string;
  data?: ArrayBuffer | ArrayBufferView<ArrayBuffer>;
  /** Where it was taken */
  lonLat: LonLat;
  /** Degrees clockwise from the north of the photo's middle (0 by default) */
  heading?: number;
  /** `'flat'` (the default) or `'equirectangular'`: a 360° photo, its middle at `heading` */
  projection?: 'flat' | 'equirectangular';
  /** A flat photo's field of view across, degrees (70 by default) */
  fov?: number;
  /** Degrees of a 360° photo shown round its heading (120 by default) */
  span?: number;
  /** Metres of its camera above the ground (2 by default) */
  height?: number;
  /** Metres from its camera to the photo drawn (15 by default) */
  distance?: number;
  before?: Layer;
}

/** A photo's surface: positions (glTF: x left, y up, z ahead, metres from its foot), image coordinates, triangles */
export interface PhotoMesh {
  positions: number[];
  uvs: number[];
  indices: number[];
}

/** Degrees between the rows and the columns of a 360° photo's band */
const STEP = 5;
/** Degrees of a 360° photo shown above and below the horizon */
const TILT = 40;

/** Degrees to radians */
const rad = (degrees: number): number => (degrees * Math.PI) / 180;

/**
 * The surface a photo is drawn on, `aspect` its width over its height: a flat photo on a frame `distance` ahead
 * spanning its field of view; a 360° photo on a band `distance` round its camera, its columns at their bearings and its
 * rows at their heights over the horizon, as the camera saw them
 */
export const photoMesh = (options: Omit<PhotoOptions, 'lonLat'>, aspect: number): PhotoMesh => {
  const { projection = 'flat', fov = 70, span = 120, height = 2, distance = 15 } = options;
  // A grid of columns (left to right) and rows (top to bottom): its points and their image coordinates
  const grid = (
    columns: number[],
    rows: number[],
    at: (column: number, row: number) => [x: number, y: number, z: number, u: number, v: number],
  ): PhotoMesh => {
    const points = rows.flatMap((row) => columns.map((column) => at(column, row)));
    const indices = rows.slice(1).flatMap((_, r) =>
      columns.slice(1).flatMap((_, c) => {
        const [a, b] = [r * columns.length + c, r * columns.length + c + 1];
        const [d, e] = [a + columns.length, b + columns.length];

        // Facing the camera
        return [a, d, b, b, d, e];
      }),
    );

    return {
      positions: points.flatMap(([x, y, z]) => [x, y, z]),
      uvs: points.flatMap(([, , , u, v]) => [u, v]),
      indices,
    };
  };

  if (projection === 'flat') {
    const half = distance * Math.tan(rad(Math.min(fov, 170) / 2));

    // Its left (u 0) at +x, glTF's left; its top (v 0) up
    return grid([0, 1], [0, 1], (u, v) => [half * (1 - 2 * u), height + (half / aspect) * (1 - 2 * v), distance, u, v]);
  }

  const range = (from: number, to: number) =>
    Array.from({ length: Math.round((to - from) / STEP) + 1 }, (_, i) => from + i * STEP);
  const half = Math.min(span, 360) / 2;

  // Bearing `theta` right of the heading, `phi` above the horizon: in the image at u 0.5 + theta / 360, v 0.5 - phi / 180
  return grid(range(-half, half), range(-TILT, TILT).reverse(), (theta, phi) => [
    -distance * Math.sin(rad(theta)),
    height + distance * Math.tan(rad(phi)),
    distance * Math.cos(rad(theta)),
    0.5 + theta / 360,
    0.5 - phi / 180,
  ]);
};

/** The width and height of a JPEG or a PNG from its header, undefined for another image */
export const imageSize = (bytes: Uint8Array): [width: number, height: number] | undefined => {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  // PNG: its IHDR chunk first
  if (bytes.length >= 24 && view.getUint32(0) === 0x89504e47) return [view.getUint32(16), view.getUint32(20)];
  if (bytes.length < 4 || view.getUint16(0) !== 0xffd8) return undefined;

  // JPEG: the segments up to a start of frame (C0 to CF, but C4, C8 and CC)
  for (let at = 2; at + 9 < bytes.length; ) {
    const marker = view.getUint16(at);
    const length = view.getUint16(at + 2);

    if ((marker & 0xff00) !== 0xff00) return undefined;
    if (marker >= 0xffc0 && marker <= 0xffcf && ![0xffc4, 0xffc8, 0xffcc].includes(marker))
      return [view.getUint16(at + 7), view.getUint16(at + 5)];
    at += 2 + length;
  }

  return undefined;
};

/** A photo as a glTF binary: its surface (`photoMesh`) textured by its image, unlit, both sides drawn */
export const photoModel = (image: Uint8Array, options: Omit<PhotoOptions, 'lonLat'> = {}): Uint8Array<ArrayBuffer> => {
  const [width, height] = imageSize(image) ?? [4, 3];
  const mesh = photoMesh(options, width / height);
  const floats = new Float32Array([...mesh.positions, ...mesh.uvs]);
  const indices = new Uint32Array(mesh.indices);
  const parts = [new Uint8Array(floats.buffer), new Uint8Array(indices.buffer), image];
  // Each part 4-byte aligned in the buffer
  const offsets = parts.map((_, i) => parts.slice(0, i).reduce((n, p) => n + Math.ceil(p.byteLength / 4) * 4, 0));
  const bin = new Uint8Array((offsets.at(-1) ?? 0) + image.byteLength);

  parts.forEach((p, i) => {
    bin.set(p, offsets[i]);
  });

  const count = mesh.positions.length / 3;
  const gltf = {
    asset: { version: '2.0', generator: 'isard' },
    extensionsUsed: ['KHR_materials_unlit'],
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0, TEXCOORD_0: 1 }, indices: 2, material: 0 }] }],
    materials: [
      {
        pbrMetallicRoughness: { baseColorTexture: { index: 0 }, metallicFactor: 0, roughnessFactor: 1 },
        extensions: { KHR_materials_unlit: {} },
        doubleSided: true,
      },
    ],
    textures: [{ source: 0, sampler: 0 }],
    samplers: [{ magFilter: 9729, minFilter: 9987, wrapS: 33071, wrapT: 33071 }],
    images: [{ bufferView: 3, mimeType: image[0] === 0x89 ? 'image/png' : 'image/jpeg' }],
    accessors: [
      { bufferView: 0, componentType: 5126, count, type: 'VEC3', ...bounds(mesh.positions) },
      { bufferView: 1, componentType: 5126, count, type: 'VEC2' },
      { bufferView: 2, componentType: 5125, count: indices.length, type: 'SCALAR' },
    ],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: mesh.positions.length * 4, target: 34962 },
      { buffer: 0, byteOffset: mesh.positions.length * 4, byteLength: mesh.uvs.length * 4, target: 34962 },
      { buffer: 0, byteOffset: offsets[1], byteLength: indices.byteLength, target: 34963 },
      { buffer: 0, byteOffset: offsets[2], byteLength: image.byteLength },
    ],
    buffers: [{ byteLength: bin.byteLength }],
  };

  return glbOf(gltf, bin);
};

/** The bytes of a photo's image: given, or read from its URL (with the map's request headers) */
const imageOf = async ({ url, data }: PhotoOptions): Promise<Uint8Array> => {
  if (data)
    return ArrayBuffer.isView(data)
      ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
      : new Uint8Array(data);
  if (!url) throw new Error('isard: a photo needs a url or data');

  const response = await fetch(url, withHeaders(url));

  if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);

  return new Uint8Array(await response.arrayBuffer());
};

/** The photo's layer (`addModels`: the map's), its image read */
export const addPhoto = async (
  addModels: (options: ModelOptions & { before?: Layer }) => ModelLayer,
  options: PhotoOptions,
): Promise<ModelLayer> => {
  const data = photoModel(await imageOf(options), options);

  return addModels({
    data,
    instances: [{ lonLat: options.lonLat, heading: options.heading ?? 0 }],
    ...(options.before && { before: options.before }),
  });
};
