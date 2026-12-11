/**
 * The decoding jobs: fetches 3D Tiles content, decodes it with the 3D Tiles module (loaded with the first tile), its
 * Draco geometry and KTX2 textures with isard's Draco and KTX2 modules (loaded on first use), its
 * other images with createImageBitmap (an opaque one then compressed for the GPU, BC1 or ETC1, where it has the
 * format), then transfers GPU-ready arrays back. The chunks of COPC point clouds are
 * fetched by range requests and decoded by the point cloud module (the LAZ decoder), loaded with the first one. The
 * raster tiles whose edges the engine reads (the orthophotos padded with white) are decoded here with those edges. An
 * IFC model is read by the IFC module and meshed by web-ifc (loaded from its folder with the first one) storey by
 * storey, its file kept open for its elements' properties until its layer goes.
 */

import { readFeatureFile, transfersOf } from '../data/files.ts';
import { fetchOk, httpError, request } from '../util/fetch.ts';
import { readAtMost } from '../util/read.ts';
import { checkUrl, setRequestRules } from '../util/requests.ts';
import initCollada, { colladaImages, decodeCollada } from '../wasm/isard_collada.js';
import initDraco, { decodeDraco } from '../wasm/isard_draco.js';
import initIfc, { IfcFile } from '../wasm/isard_ifc.js';
import initKtx2, { type TextureFormats, transcodeKtx2 } from '../wasm/isard_ktx2.js';
import initPoints, { decodeCopc, decodeLazFile, decodePotree, readLidarHdTile } from '../wasm/isard_points.js';
import initPotree, { decodePotree as decodeBrotliPotree } from '../wasm/isard_potree.js';
import initSog, { decodeTile as decodeSog } from '../wasm/isard_sog.js';
import type { DecodedPrimitive } from '../wasm/isard_tiles3d.js';
import initTiles3d, { compressImage, decodeTile, dracoRequests, spzRequests } from '../wasm/isard_tiles3d.js';
import { type DecoderModules, type IfcStoreyPart, WEB_IFC, type WorkerReply, type WorkerRequest } from './protocol.ts';

/** The 3D Tiles module: its URL, and its instance once loaded */
let tiles3dUrl = '';
let ready: Promise<unknown> | undefined;
let decoders: DecoderModules = { draco: '', ktx2: '', collada: '', ifc: '' };
/** The Draco, KTX2, COLLADA and IFC modules' instances, once loaded */
let draco: Promise<unknown> | undefined;
let ktx2: Promise<unknown> | undefined;
let collada: Promise<unknown> | undefined;
let ifc: Promise<unknown> | undefined;
let formats: TextureFormats = { astc: false, bptc: false, etc: false, s3tc: false };
/** The SOG module (the 3D Tiles module with SOG's WebP images decoded): its URL, and its instance once loaded */
let sogUrl = '';
let potreeUrl = '';
let potree: Promise<unknown> | undefined;
let sog: Promise<unknown> | undefined;
/** The point cloud module: its URL, and its instance once loaded */
let pointsUrl = '';

/**
 * A decoded image compressed for the GPU with its mip levels, in BC1 or else ETC1 (read as ETC2 RGB): an eighth of
 * the memory of RGBA8. Undefined where the GPU has neither, or for an image with transparent pixels or sides that are
 * not multiples of 4 (kept as a bitmap); the bitmap closed otherwise
 */
const compressed = (bitmap: ImageBitmap): Pick<DecodedPrimitive, 'bitmap' | 'texture'> | undefined => {
  const format = [formats.s3tc && 0x83f0, formats.etc && 0x9274].find((f) => typeof f === 'number');
  const { width, height } = bitmap;

  if (format === undefined || width % 4 !== 0 || height % 4 !== 0) return undefined;

  const context = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });

  if (!context) return undefined;

  context.drawImage(bitmap, 0, 0);

  const pixels = context.getImageData(0, 0, width, height).data;
  const texture = compressImage(new Uint8Array(pixels.buffer), width, height, format);

  if (!texture) return undefined;

  bitmap.close();

  return { bitmap: null, texture };
};

/** A KTX2 image transcoded for the GPU by the KTX2 module, loaded with the first KTX2 image */
const transcoded = async (image: Uint8Array) => {
  ktx2 ??= initKtx2({ module_or_path: request(decoders.ktx2) });
  await ktx2;

  return transcodeKtx2(image, formats);
};

let points: Promise<unknown> | undefined;
const controllers = new Map<number, AbortController>();

/** Where a job's reply goes, with the buffers it transfers: a worker's `postMessage`, or the page's own decoder
 * (`PageDecoder`) */
export type Reply = (message: WorkerReply, transfer?: Transferable[]) => void;

/** Does the job of a message; its reply goes to `reply`, given with each message. A worker passes its `postMessage`;
 * the page, when it has no workers (`workers: false`), runs the same jobs itself */
export const handleMessage = (message: WorkerRequest, reply: Reply): void => {
  switch (message.type) {
    case 'requests':
      setRequestRules(message.rules);
      break;
    case 'init':
      tiles3dUrl = message.tiles3d;
      decoders = message.decoders;
      formats = message.formats;
      pointsUrl = message.points;
      sogUrl = message.sog;
      potreeUrl = message.potree;
      break;
    case 'points':
      void loadPoints(message, reply);
      break;
    case 'lidarHdTile':
      void loadLidarHdTile(message, reply);
      break;
    case 'pointsFile':
      void loadPointsFile(message, reply);
      break;
    case 'potree':
      void loadPotree(message, reply);
      break;
    case 'image':
      void decodeImage(message.id, message.blob, message.size, reply);
      break;
    case 'pixels':
      void decodePixels(message.id, message.blob, message.size, reply);
      break;
    case 'features':
      void readFeatures(message, reply);
      break;
    case 'abort':
      controllers.get(message.id)?.abort();
      break;
    case 'forget':
      ifcFiles.get(message.id)?.free();
      ifcFiles.delete(message.id);
      break;
    case 'ifcProperties':
      reply({
        type: 'ifcProperties',
        id: message.id,
        properties: ifcFiles.get(message.model)?.properties(message.element) ?? '{}',
      });
      break;
    case 'load':
      if (message.format === 'collada') {
        void loadCollada(message, reply);
        break;
      }
      if (message.format === 'ifc') {
        void loadIfc(message, reply);
        break;
      }
      void load(
        message.id,
        message.url,
        message.transform,
        message.yUp,
        message.reload,
        message.quantized,
        message.compressed,
        message.priority,
        reply,
      );
      break;
  }
};

/** The 3D Tiles and glTF decoder's module, compiled once */
const tiles3dReady = (): Promise<unknown> => {
  ready ??= initTiles3d({ module_or_path: request(tiles3dUrl) });

  return ready;
};

/** @internal Compiles the decoder's module at `url` ahead of the first job: the page decoding (`workers: false`) does it while
 * the engine loads, so its first model does not wait for it; a failure is said by the first job */
export const prepare = (url: string | URL): void => {
  tiles3dUrl ||= String(url);
  tiles3dReady().catch(() => undefined);
};

/** The COLLADA module, compiled with the first COLLADA model */
const colladaReady = (): Promise<unknown> => {
  collada ??= initCollada({ module_or_path: request(decoders.collada) });

  return collada;
};

/**
 * A COLLADA document (`addModels({ format: 'collada' })`) decoded by the COLLADA module (loaded with the first one,
 * compiled while the document downloads) into a mesh in words (`Mesh::to_words`), as the threads hand a model over
 * natively. Its textures are those the page gave (`images`), else fetched next to it; one that fails is left empty
 * (its material takes its color). An abort while they download rejects the job
 */
const loadCollada = async (
  { id, url, transform, priority, images = {} }: Extract<WorkerRequest, { type: 'load' }>,
  reply: Reply,
): Promise<void> => {
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    colladaReady().catch(() => undefined);

    // Fetch priority: not yet in TypeScript's lib
    const init: RequestInit & { priority?: 'high' | 'low' } = {
      signal: controller.signal,
      ...(priority ? { priority } : {}),
    };
    const document = new Uint8Array(await (await fetchOk(url, init)).arrayBuffer());

    await colladaReady();

    const paths = colladaImages(document);
    const textures = await Promise.all(
      paths.map(async (path) => {
        // A path that does not resolve (against a `blob:` document's URL) fails as a request that fails
        const response = await Promise.resolve()
          .then(() => request(images[path] ?? new URL(path, url), init))
          .catch(() => undefined);

        return response?.ok ? new Uint8Array(await response.arrayBuffer()) : new Uint8Array();
      }),
    );

    controller.signal.throwIfAborted();

    const words = decodeCollada(document, paths, textures, transform);

    reply({ type: 'model', id, words }, [words.buffer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** What isard uses of web-ifc's API (ThatOpen, MPL-2.0): a file opened, the meshes of some of its products streamed,
 * its shift to the origin */
interface WebIfcApi {
  SetWasmPath(path: string, absolute: boolean): void;
  Init(): Promise<void>;
  OpenModel(data: Uint8Array, settings: { COORDINATE_TO_ORIGIN: boolean }): number;
  CloseModel(model: number): void;
  StreamMeshes(model: number, ids: number[], callback: (mesh: WebIfcMesh) => void): void;
  GetGeometry(model: number, id: number): WebIfcGeometry;
  GetVertexArray(pointer: number, size: number): Float32Array;
  GetIndexArray(pointer: number, size: number): Uint32Array;
  GetCoordinationMatrix(model: number): number[];
  wasmModule: { StreamMeshes(model: number, ids: number[], callback: (mesh: WebIfcMesh) => void): void };
}

/** A product's geometries as web-ifc streams them, each placed by its matrix, in its color */
interface WebIfcMesh {
  expressID: number;
  geometries: {
    size(): number;
    get(i: number): {
      geometryExpressID: number;
      flatTransformation: number[];
      color: { x: number; y: number; z: number; w: number };
    };
  };
}

/** A geometry's vertices (six numbers each: position, normal) and triangles in web-ifc's memory */
interface WebIfcGeometry {
  GetVertexData(): number;
  GetVertexDataSize(): number;
  GetIndexData(): number;
  GetIndexDataSize(): number;
  delete(): void;
}

/** web-ifc by its folder, imported and initialised with the first IFC model (a failure tried again by the next) */
const webIfcs = new Map<string, Promise<WebIfcApi>>();

const webIfc = (base: string): Promise<WebIfcApi> => {
  const known = webIfcs.get(base);

  if (known) return known;

  const loaded = import(/* @vite-ignore */ `${base}web-ifc-api.js`).then(
    async (module: { IfcAPI: new () => WebIfcApi }) => {
      const api = new module.IfcAPI();

      api.SetWasmPath(base, true);
      await api.Init();

      return api;
    },
  );

  webIfcs.set(base, loaded);
  loaded.catch(() => webIfcs.delete(base));

  return loaded;
};

/** Arrays put one after the other */
const joined = <T extends Float32Array | Uint32Array>(Kind: new (length: number) => T, parts: readonly T[]): T => {
  const out = new Kind(parts.reduce((n, p) => n + p.length, 0));

  parts.reduce((at, p) => {
    out.set(p, at);

    return at + p.length;
  }, 0);

  return out;
};

/** The parts of products `products` of an IFC file web-ifc opened (`model`) as web-ifc meshes them: each placed
 * geometry of a product, its product's IFC number, its color, its positions (metres, in the model's y-up frame turned
 * half a turn round y: its north toward +z, glTF's front) and its triangles, one after the other in flat arrays;
 * web-ifc's shift of the model toward the origin (set by the first geometry it meshed) */
const meshIfc = (api: WebIfcApi, model: number, products: number[]) => {
  const ids: number[] = [];
  const colors: number[] = [];
  const vertexCounts: number[] = [];
  const indexCounts: number[] = [];
  const positions: Float32Array[] = [];
  const indices: Uint32Array[] = [];
  const add = (mesh: WebIfcMesh) => {
    for (let i = 0; i < mesh.geometries.size(); i++) {
      const placed = mesh.geometries.get(i);
      const geometry = api.GetGeometry(model, placed.geometryExpressID);
      const v = api.GetVertexArray(geometry.GetVertexData(), geometry.GetVertexDataSize());
      const [m0 = 1, m1 = 0, m2 = 0, , m4 = 0, m5 = 1, m6 = 0, , m8 = 0, m9 = 0, m10 = 1, , m12 = 0, m13 = 0, m14 = 0] =
        placed.flatTransformation;
      const part = new Float32Array((v.length / 6) * 3);

      for (let k = 0, p = 0; k < v.length; k += 6, p += 3) {
        const [x = 0, y = 0, z = 0] = [v[k], v[k + 1], v[k + 2]];

        part[p] = -(m0 * x + m4 * y + m8 * z + m12);
        part[p + 1] = m1 * x + m5 * y + m9 * z + m13;
        part[p + 2] = -(m2 * x + m6 * y + m10 * z + m14);
      }

      const triangles = api.GetIndexArray(geometry.GetIndexData(), geometry.GetIndexDataSize()).slice();
      const { x, y, z, w } = placed.color;

      ids.push(mesh.expressID);
      colors.push(x, y, z, w);
      vertexCounts.push(part.length / 3);
      indexCounts.push(triangles.length);
      positions.push(part);
      indices.push(triangles);
      geometry.delete();
    }
  };

  // web-ifc 0.0.78's browser build takes fewer arguments than its API passes: called directly then
  try {
    api.StreamMeshes(model, products, add);
  } catch (error) {
    if (!/arguments/.test(String(error))) throw error;
    api.wasmModule.StreamMeshes(model, products, add);
  }

  return {
    ids: Uint32Array.from(ids),
    colors: Float32Array.from(colors),
    vertexCounts: Uint32Array.from(vertexCounts),
    indexCounts: Uint32Array.from(indexCounts),
    positions: joined(Float32Array, positions),
    indices: joined(Uint32Array, indices),
    shift: Float64Array.from(api.GetCoordinationMatrix(model).slice(12, 15)),
  };
};

/** The IFC files kept open by job: each model's elements' properties read when picked, until its layer goes
 * (`forget`) */
const ifcFiles = new Map<number, IfcFile>();

/**
 * An IFC file (`addModels({ format: 'ifc' })`): fetched while web-ifc (from its folder, `webIfc`) and the IFC module
 * load, read by the IFC module (its storeys, elements and place), then meshed storey by storey (`meshStoreys`). The
 * file is kept for its elements' properties until the layer goes (`forget`). An abort while it downloads or between
 * two storeys rejects the job
 */
const loadIfc = async (
  { id, url, priority, webIfc: base = WEB_IFC }: Extract<WorkerRequest, { type: 'load' }>,
  reply: Reply,
): Promise<void> => {
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    // web-ifc is imported from there
    checkUrl(base);
    ifc ??= initIfc({ module_or_path: request(decoders.ifc) });

    // Fetch priority: not yet in TypeScript's lib
    const init: RequestInit & { priority?: 'high' | 'low' } = {
      signal: controller.signal,
      ...(priority ? { priority } : {}),
    };
    const [response, api] = await Promise.all([fetchOk(url, init), webIfc(base), ifc]);
    const document = new Uint8Array(await response.arrayBuffer());
    const file = new IfcFile(document);

    try {
      await meshStoreys(api, document, file, controller.signal, (part) =>
        reply({ type: 'ifcStorey', id, ...part }, [part.words.buffer]),
      );
      ifcFiles.set(id, file);
    } catch (error) {
      file.free();
      throw error;
    }
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/**
 * An IFC file's storeys meshed by web-ifc from the lowest up, each storey's primitives (`IfcFile.meshStorey`, in words)
 * handed to `arrived` as soon as they are ready, the first one with the summary (`IfcFile.summary`'s JSON): the first
 * storey is drawn while the next ones are meshed. A storey without geometry is left out, unless it is the last (the
 * job ends with it). Between two storeys the page takes the last one in (without workers, draws it), and an abort
 * (`signal`) stops the meshing
 */
const meshStoreys = async (
  api: WebIfcApi,
  document: Uint8Array,
  file: IfcFile,
  signal: AbortSignal,
  arrived: (part: IfcStoreyPart) => void,
): Promise<void> => {
  const model = api.OpenModel(document, { COORDINATE_TO_ORIGIN: true });
  // A file without storeys still answers once, empty
  const storeys = Math.max(file.storeyCount, 1);
  let summary: string | undefined;

  try {
    for (let storey = 0; storey < storeys; storey++) {
      const parts = meshIfc(api, model, Array.from(file.storeyElements(storey)));
      const last = storey === storeys - 1;

      if (parts.ids.length === 0 && !last) continue;

      const words = file.meshStorey(
        parts.ids,
        parts.colors,
        parts.vertexCounts,
        parts.positions,
        parts.indexCounts,
        parts.indices,
        parts.shift,
      ) as BigUint64Array<ArrayBuffer>;
      // The place needs web-ifc's shift, known once it meshed a storey
      const first = summary === undefined;

      summary ??= file.summary();
      arrived({ storey, words, ...(first ? { summary } : {}), last });
      if (last) break;
      await new Promise((resolve) => setTimeout(resolve, 0));
      signal.throwIfAborted();
    }
  } finally {
    api.CloseModel(model);
  }
};

const load = async (
  id: number,
  url: string,
  transform: Float64Array,
  yUp: boolean,
  reload: boolean,
  quantized: boolean,
  compress: boolean,
  priority: 'high' | 'low' | undefined,
  reply: Reply,
): Promise<void> => {
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    await tiles3dReady();

    // A retried tile bypasses the HTTP cache: it may hold the error
    // Fetch priority (tiles in view first): not yet in TypeScript's lib
    const init: RequestInit & { priority?: 'high' | 'low' } = {
      signal: controller.signal,
      cache: reload ? 'reload' : 'default',
      ...(priority ? { priority } : {}),
    };
    const response = await fetchOk(url, init);

    const bytes = new Uint8Array(await response.arrayBuffer());
    // A zip: a SOG file of splats (`addSplats`), by its own module
    const zip = bytes[0] === 0x50 && bytes[1] === 0x4b && bytes[2] === 3 && bytes[3] === 4;

    sog ??= zip ? initSog({ module_or_path: request(sogUrl) }) : undefined;
    // The SPZ streams of splats inflated and the Draco geometry decoded by the Draco module (loaded with the first
    // tile that has some), then the tile itself by the 3D Tiles module
    const requests = zip ? [] : dracoRequests(bytes);
    const streams = zip ? [] : spzRequests(bytes);
    const spz = streams.length > 0 ? await Promise.all(streams.map(gunzip)) : undefined;
    if (zip) await sog;
    if (requests.length > 0) {
      draco ??= initDraco({ module_or_path: request(decoders.draco) });
      await draco;
    }

    const geometries = requests.length > 0 ? requests.map(decodeDraco) : undefined;
    const tile = zip
      ? decodeSog(bytes, transform, yUp, undefined, undefined, false)
      : decodeTile(bytes, transform, yUp, geometries, spz, quantized);

    // An image shared by primitives (instanced meshes) is decoded once: the engine then shares its texture
    type Image = NonNullable<(typeof tile.primitives)[number]['image']>;

    const decoded = new Map<Image, Promise<Pick<DecodedPrimitive, 'bitmap' | 'texture'>>>();
    const decode = (image: Image, mime: string | undefined) => {
      const cached = decoded.get(image);

      if (cached) return cached;

      const pending =
        mime === 'image/ktx2'
          ? transcoded(image).then((texture) => ({ bitmap: null, texture }))
          : createImageBitmap(new Blob([image], { type: mime ?? '' }), { premultiplyAlpha: 'none' }).then(
              (bitmap) => (compress && compressed(bitmap)) || { bitmap },
            );

      decoded.set(image, pending);

      return pending;
    };
    const vertices = tile.points ?? [];
    const splats = tile.splats ?? [];
    const primitives = await Promise.all(
      tile.primitives.map(
        async ({
          vertices,
          indices,
          image,
          mime,
          color,
          features,
          skin,
          morph,
          morphSet,
        }): Promise<DecodedPrimitive> => ({
          vertices,
          indices,
          ...(color ? { color } : {}),
          ...(features ? { features } : {}),
          ...(skin ? { skin } : {}),
          ...(morph && morphSet !== undefined ? { morph, morphSet } : {}),
          ...(image ? await decode(image, mime) : { bitmap: null }),
        }),
      ),
    );
    // Each object once: a buffer or bitmap listed twice makes the transfer throw
    const transfer = new Set<Transferable>();

    primitives.forEach((p) => {
      transfer.add(p.vertices.buffer);
      transfer.add(p.indices.buffer);
      if (p.color) transfer.add(p.color.buffer);
      if (p.features) transfer.add(p.features.buffer);
      if (p.skin) transfer.add(p.skin.buffer);
      if (p.morph) transfer.add(p.morph.buffer);
      if (p.bitmap) transfer.add(p.bitmap);
      p.texture?.levels.forEach((level) => {
        transfer.add(level.data.buffer);
      });
    });
    vertices.forEach((v) => {
      transfer.add(v.buffer);
    });
    splats.forEach((v) => {
      transfer.add(v.buffer);
    });

    const decodedTile = {
      anchor: tile.anchor,
      ...(tile.quantization ? { quantization: tile.quantization } : {}),
      primitives,
      ...(vertices.length > 0 ? { points: vertices } : {}),
      ...(splats.length > 0 ? { splats } : {}),
      ...(tile.properties ? { properties: tile.properties } : {}),
      ...(tile.rig ? { rig: tile.rig } : {}),
    };

    if (tile.rig) transfer.add(tile.rig.buffer);
    if (tile.quantization) transfer.add(tile.quantization.buffer);
    reply({ type: 'tile', id, tile: decodedTile }, [...transfer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** The canvas the raster tiles' edges are read from, of the last tiles' side */
let edgesCanvas: OffscreenCanvasRenderingContext2D | undefined;

/** An image's four edges, `size` RGBA8 pixels each: the top and bottom rows from the left, the left and right columns
 * from the top (`raster::blank::edges`, which the engine reads) */
const imageEdges = (bitmap: ImageBitmap, size: number): Uint8Array<ArrayBuffer> => {
  if (edgesCanvas?.canvas.width !== size) {
    edgesCanvas = new OffscreenCanvas(size, size).getContext('2d', { willReadFrequently: true }) ?? undefined;
  }
  if (!edgesCanvas) throw new Error('isard: no 2D context');

  const g = edgesCanvas;
  const last = size - 1;
  const edges = new Uint8Array(size * 16);

  // The former tile's pixels replaced, transparent ones included
  g.globalCompositeOperation = 'copy';
  g.drawImage(bitmap, 0, 0);
  const rows = [
    g.getImageData(0, 0, size, 1),
    g.getImageData(0, last, size, 1),
    g.getImageData(0, 0, 1, size),
    g.getImageData(last, 0, 1, size),
  ];

  rows.forEach((edge, i) => {
    edges.set(edge.data, i * size * 4);
  });

  return edges;
};

/** A raster tile's image decoded at `size` × `size` as the engine decodes it in the page, and its four edges' pixels,
 * read here rather than on the page's main thread */
const decodeImage = async (id: number, blob: Blob, size: number, reply: Reply): Promise<void> => {
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const bitmap = await createImageBitmap(blob, {
      premultiplyAlpha: 'none',
      colorSpaceConversion: 'none',
      resizeWidth: size,
      resizeHeight: size,
    });

    try {
      if (controller.signal.aborted) throw new DOMException('image aborted', 'AbortError');

      const edges = imageEdges(bitmap, size);

      reply({ type: 'image', id, image: { bitmap, edges } }, [bitmap, edges.buffer]);
    } catch (error) {
      bitmap.close();
      throw error;
    }
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** The canvas images are read back from as pixels, of the last images' side */
let pixelsCanvas: OffscreenCanvasRenderingContext2D | undefined;

/** An image's pixels at `size` × `size`, read as data (a relief's altitudes in their colors, unpacked by the engine):
 * straight alpha, its colors as they are, another size resized to the nearest pixel (an interpolated color is no
 * value) */
const decodePixels = async (id: number, blob: Blob, size: number, reply: Reply): Promise<void> => {
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const bitmap = await createImageBitmap(blob, {
      premultiplyAlpha: 'none',
      colorSpaceConversion: 'none',
      resizeWidth: size,
      resizeHeight: size,
      resizeQuality: 'pixelated',
    });

    try {
      if (controller.signal.aborted) throw new DOMException('image aborted', 'AbortError');
      if (pixelsCanvas?.canvas.width !== size) {
        pixelsCanvas = new OffscreenCanvas(size, size).getContext('2d', { willReadFrequently: true }) ?? undefined;
      }
      if (!pixelsCanvas) throw new Error('isard: no 2D context');

      pixelsCanvas.globalCompositeOperation = 'copy';
      pixelsCanvas.drawImage(bitmap, 0, 0);

      const pixels = new Uint8Array(pixelsCanvas.getImageData(0, 0, size, size).data.buffer);

      reply({ type: 'pixels', id, pixels }, [pixels.buffer]);
    } finally {
      bitmap.close();
    }
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** A feature layer's file read in its kind, its columns moved to the page */
const readFeatures = async (message: Extract<WorkerRequest, { type: 'features' }>, reply: Reply): Promise<void> => {
  const { id, file, kind, module } = message;
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const features = await readFeatureFile(file, kind, module, controller.signal);

    reply({ type: 'features', id, features }, transfersOf(features));
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** An SPZ stream inflated (gzip, by the browser) */
const gunzip = async ({ view, data }: { view: number; data: Uint8Array<ArrayBuffer> }) => {
  const stream = new Blob([data]).stream().pipeThrough(new DecompressionStream('gzip'));

  return { view, data: new Uint8Array(await new Response(stream).arrayBuffer()) };
};

/** Attempts at a chunk the server turned away for too many requests (HTTP 429), and the first pause (ms, doubled) */
const BUSY_ATTEMPTS = 4;
const BUSY_PAUSE_MS = 1000;

const sleep = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const timer = setTimeout(resolve, ms);

    signal.addEventListener('abort', () => {
      clearTimeout(timer);
      reject(new DOMException('aborted', 'AbortError'));
    });
  });

/** A range of a file; a server that ignores the range (200 for more than asked) is an error, its body not read */
const fetchRange = async (
  url: string,
  offset: number,
  size: number,
  signal: AbortSignal,
  priority: 'high' | 'low' | undefined,
): Promise<Uint8Array> => {
  for (let attempt = 1; ; attempt += 1) {
    const init: RequestInit & { priority?: 'high' | 'low' } = {
      signal,
      headers: { Range: `bytes=${offset}-${offset + Math.max(size, 1) - 1}` },
      ...(priority ? { priority } : {}),
    };
    const response = await request(url, init);

    if (response.status === 429 && attempt < BUSY_ATTEMPTS) {
      const after = Number(response.headers.get('Retry-After'));

      await sleep(after > 0 ? after * 1000 : BUSY_PAUSE_MS * 2 ** (attempt - 1), signal);
      continue;
    }
    if (!response.ok) throw httpError(url, response.status);
    if (response.status !== 206) {
      // The whole file: taken only if it is no bigger than the range asked for (a small file), its length told or,
      // without one, read no further than that; a bigger one means the server ignores ranges (each node would read
      // the whole file)
      const told = response.headers.get('Content-Length');
      const tooBig = told !== null && !(Number(told) <= size);
      const whole = tooBig ? undefined : await readAtMost(response, size);

      if (!whole) {
        if (tooBig) await response.body?.cancel();
        throw new Error('the server ignores range requests (HTTP 206 expected)');
      }

      return whole.subarray(offset, offset + size);
    }

    return new Uint8Array(await response.arrayBuffer());
  }
};

/** The bytes of a response, an error status thrown */
const okBytes = async (response: Response, url: string): Promise<Uint8Array> => {
  if (!response.ok) throw httpError(url, response.status);

  return new Uint8Array(await response.arrayBuffer());
};

/** A whole file */
const fetchFile = async (
  url: string,
  signal: AbortSignal,
  priority: 'high' | 'low' | undefined,
): Promise<Uint8Array> => {
  return okBytes(await request(url, { signal, ...(priority ? { priority } : {}) }), url);
};

/** The point cloud module, loaded once (a failure tried again by the next node) */
const pointsModule = (): Promise<unknown> => {
  points ??= initPoints({ module_or_path: request(pointsUrl) }).catch((error: unknown) => {
    points = undefined;
    throw error;
  });

  return points;
};

/** The files of a vector tile of LiDAR HD's tiles, fetched and read by the point cloud module; none where there is no
 * tile (404) */
const loadLidarHdTile = async (
  message: Extract<WorkerRequest, { type: 'lidarHdTile' }>,
  reply: Reply,
): Promise<void> => {
  const { id, url, tile } = message;

  try {
    const [response] = await Promise.all([request(url), pointsModule()]);
    const files =
      response.status === 404
        ? new Uint8Array()
        : (readLidarHdTile(await okBytes(response, url), Uint32Array.from(tile)) as Uint8Array<ArrayBuffer>);

    reply({ type: 'points', id, vertices: files }, [files.buffer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: false });
  }
};

/** The points of an EPT or Potree 1.x node: its whole LAS or LAZ file fetched, decompressed and positioned by the point cloud
 * module */
const loadPointsFile = async (message: Extract<WorkerRequest, { type: 'pointsFile' }>, reply: Reply): Promise<void> => {
  const { id, url, grid, priority } = message;
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const [bytes] = await Promise.all([fetchFile(url, controller.signal, priority), pointsModule()]);
    const vertices = decodeLazFile(bytes, grid) as Uint8Array<ArrayBuffer>;

    reply({ type: 'points', id, vertices }, [vertices.buffer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** The points of a Potree node: its range of `octree.bin` (2.0) or its whole file (1.x, `size` 0) fetched, decoded
 * (decompressed first when BROTLI) and positioned by the point cloud module */
const loadPotree = async (message: Extract<WorkerRequest, { type: 'potree' }>, reply: Reply): Promise<void> => {
  const { id, url, offset, size, layout, grid, count, priority } = message;
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    // BROTLI (the layout's first number): the Potree module, loaded with the first such node
    const brotli = layout[0] !== 0;

    potree ??= brotli
      ? initPotree({ module_or_path: request(potreeUrl) }).catch((error: unknown) => {
          potree = undefined;
          throw error;
        })
      : undefined;

    const [bytes] = await Promise.all([
      size > 0
        ? fetchRange(url, offset, size, controller.signal, priority)
        : fetchFile(url, controller.signal, priority),
      brotli ? potree : pointsModule(),
    ]);
    const decode = brotli ? decodeBrotliPotree : decodePotree;
    const vertices = decode(bytes, layout, grid, count) as Uint8Array<ArrayBuffer>;

    reply({ type: 'points', id, vertices }, [vertices.buffer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};

/** The points of a COPC node: its chunk fetched, decompressed and positioned by the point cloud module */
const loadPoints = async (message: Extract<WorkerRequest, { type: 'points' }>, reply: Reply): Promise<void> => {
  const { id, url, offset, size, laz, layout, grid, count, priority } = message;
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const [bytes] = await Promise.all([fetchRange(url, offset, size, controller.signal, priority), pointsModule()]);
    const vertices = decodeCopc(bytes, laz, layout, grid, count) as Uint8Array<ArrayBuffer>;

    reply({ type: 'points', id, vertices }, [vertices.buffer]);
  } catch (error) {
    reply({ type: 'error', id, error: String(error), aborted: controller.signal.aborted });
  } finally {
    controllers.delete(id);
  }
};
