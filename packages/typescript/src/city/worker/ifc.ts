/**
 * An IFC model's file as a task worker runs it (`decoding/task-runner.ts`): meshed by web-ifc (ThatOpen, MPL-2.0,
 * imported from the folder the page gives), its parts put together storey by storey by the IFC module, which keeps the
 * file open for its elements' properties.
 */

import { type Answer, moduleReady, type Running } from '../../decoding/task-modules.ts';
import { modelUrl } from '../../decoding/tasks.ts';
import { fetchOk } from '../../util/fetch.ts';
import { checkUrl } from '../../util/requests.ts';
import initIfc, { IfcFile } from '../../wasm/isard_ifc.js';

/** One storey of an IFC file as it is meshed: its index in the summary's storeys, its primitives in words
 * (`IfcFile.meshStorey`); the summary (`IfcFile.summary`'s JSON) with the first one; whether it is the file's last */
interface IfcStoreyPart {
  storey: number;
  words: BigUint64Array<ArrayBuffer>;
  summary?: string;
  last: boolean;
}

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
        const x = v[k] ?? 0;
        const y = v[k + 1] ?? 0;
        const z = v[k + 2] ?? 0;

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

/** The IFC files kept open by task: each model's elements' properties read when picked, until its layer goes
 * (`forget`) */
const ifcFiles = new Map<number, IfcFile>();

/**
 * An IFC file (`addModels({ format: 'ifc' })`, at the URL `input` names): fetched while web-ifc (from its folder, `base`) and the IFC module
 * load, read by the IFC module (its storeys, elements and place), then meshed storey by storey (`meshStoreys`), each
 * storey before the last answered as it is ready (`more`). The file is kept for its elements' properties until the
 * layer goes (`forgetIfc`). An abort while it downloads or between two storeys fails the task
 */
export const runIfc = async (input: Uint8Array, base: string, { id, signal, more }: Running): Promise<Answer> => {
  // web-ifc is imported from there
  checkUrl(base);

  // Fetch priority: not yet in TypeScript's lib
  const init: RequestInit & { priority?: 'high' | 'low' } = { signal, priority: 'high' };
  const [response, api] = await Promise.all([
    fetchOk(modelUrl(input), init),
    webIfc(base),
    moduleReady('ifc', initIfc),
  ]);
  const document = new Uint8Array(await response.arrayBuffer());
  const file = new IfcFile(document);
  const ended: Answer[] = [];

  try {
    await meshStoreys(api, document, file, signal, ({ storey, words, summary, last }) => {
      const attached = { storey, ...(summary === undefined ? {} : { summary }) };

      if (last) ended.push([{ task: 'ifc', words, attached, kept: true }, [words.buffer]]);
      else more({ task: 'ifc', words, attached }, [words.buffer]);
    });

    const [answer] = ended;

    if (!answer) throw new Error('isard: an IFC file whose last storey was not meshed');
    ifcFiles.set(id, file);

    return answer;
  } catch (error) {
    file.free();
    throw error;
  }
};

/** The IFC file kept for the model of task `id` closed (`forget`) */
export const forgetIfc = (id: number): void => {
  ifcFiles.get(id)?.free();
  ifcFiles.delete(id);
};

/** The properties of element `element` of the IFC file kept for the model of task `model` (`IfcFile.properties`'
 * JSON: its sets by name); `{}` for a file not kept */
export const ifcProperties = (model: number, element: number): string =>
  ifcFiles.get(model)?.properties(element) ?? '{}';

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
