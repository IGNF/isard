/**
 * IFC models (the BIM tools' own format: Revit, ArchiCAD, Tekla, Allplan, Bonsai…) read by web-ifc (ThatOpen,
 * MPL-2.0) in a worker of their own, web-ifc fetched on first use from a CDN (or a folder of yours): each storey as a
 * glTF binary for `map.addModels({ data })`, each element a feature of it (picked by the map: `hit.index` is the
 * element's), the elements' type and name, their properties on demand, and where the site lies.
 */

import { bounds, glbOf } from '../util/gltf.ts';

/** web-ifc's build used by default: its module (`web-ifc-api.js`) and its WebAssembly (`web-ifc.wasm`) */
export const WEB_IFC = 'https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/';

export interface IfcOptions {
  /** Folder of `web-ifc-api.js` and `web-ifc.wasm` (ending with `/`; `WEB_IFC` by default): self-host them for offline
   * or locked-down networks. The worker imports the module from a `blob:` URL: a Content Security Policy needs
   * `blob:` in `worker-src` */
  webIfc?: string;
  /** Request options of the file's fetch (headers of a private source) */
  init?: RequestInit;
}

/** An element of the model (a wall, a slab, a window, a stair…) */
export interface IfcElement {
  /** Its IFC id (STEP line number) */
  id: number;
  /** Its IFC class (`IfcWall`, `IfcSlab`, `IfcWindow`…) */
  type: string;
  name: string;
  /** Its storey in `IfcModel.storeys`, -1 outside any */
  storey: number;
}

/** A storey of the model and its elements' geometry */
export interface IfcStorey {
  id: number;
  name: string;
  /** Metres above the model's origin */
  elevation: number;
  /** Its elements as a glTF binary (their features: `IfcModel.elements`' indices), in the model's frame: y up, its
   * north toward +z (`heading` 0 of an instance faces it north), its origin at the model's */
  data: Uint8Array<ArrayBuffer>;
}

/** An element's properties: its attributes, then its property and quantity sets, by name */
export type IfcProperties = Record<string, Record<string, string | number | boolean | null>>;

export interface IfcModel {
  /** Its storeys from the lowest up, elements outside any storey (the site's) in one of their own at the start */
  storeys: IfcStorey[];
  /** Its elements, the features of the storeys' models */
  elements: IfcElement[];
  /** Where its site lies (its `RefLatitude`, `RefLongitude`, `RefElevation`), if the file says */
  site?: { lonLat: [number, number]; elevation: number };
  /** An element's properties, read from the file kept open in the worker */
  properties(element: number): Promise<IfcProperties>;
  /** Closes the file and its worker */
  close(): void;
}

/**
 * The worker's code: web-ifc imported from `base`, the file opened, its meshes streamed out by element (positions
 * put in the model's frame, colors), its storeys, elements and site; then the properties asked for
 */
const WORKER = `
let api, model, W;
const text = (v) => (v && typeof v.value !== 'undefined' ? v.value : null);
const degrees = (v) => {
  const parts = text(v);
  if (!Array.isArray(parts)) return undefined;
  const [d = 0, m = 0, s = 0, u = 0] = parts;
  return d + m / 60 + s / 3600 + u / 3600e6;
};
const plain = (line) => Object.fromEntries(
  Object.entries(line ?? {})
    // Values, not references to other lines (type 5) nor lists
    .filter(([k, v]) => v && typeof v === 'object' && 'value' in v && v.type !== 5 && typeof v.value !== 'object' && k !== 'expressID')
    .map(([k, v]) => [k, v.value]),
);
onmessage = async ({ data }) => {
  try {
    if (data.type === 'open') {
      W = await import(data.base + 'web-ifc-api.js');
      api = new W.IfcAPI();
      api.SetWasmPath(data.base, true);
      await api.Init();
      model = api.OpenModel(new Uint8Array(data.bytes), { COORDINATE_TO_ORIGIN: true });
      const ids = (type) => { const v = api.GetLineIDsWithType(model, type); return Array.from({ length: v.size() }, (_, i) => v.get(i)); };
      const storeys = ids(W.IFCBUILDINGSTOREY).map((id) => {
        const line = api.GetLine(model, id);
        return { id, name: text(line.Name) ?? '', elevation: Number(text(line.Elevation) ?? 0) };
      });
      // Each element's storey, from the spatial structure
      const storeyOf = new Map();
      const walk = (node, storey) => {
        const here = String(node.type).toUpperCase() === 'IFCBUILDINGSTOREY' ? node.expressID : storey;
        storeyOf.set(node.expressID, here);
        (node.children ?? []).forEach((c) => walk(c, here));
      };
      walk(await api.properties.getSpatialStructure(model), undefined);
      const elements = [];
      const parts = [];
      api.StreamAllMeshes(model, (mesh) => {
        const id = mesh.expressID;
        const line = api.GetLine(model, id);
        const feature = elements.length;
        elements.push({ id, type: api.GetNameFromTypeCode(api.GetLineType(model, id)), name: text(line?.Name) ?? '', storey: storeyOf.get(id) ?? -1 });
        for (let i = 0; i < mesh.geometries.size(); i++) {
          const placed = mesh.geometries.get(i);
          const geometry = api.GetGeometry(model, placed.geometryExpressID);
          const v = api.GetVertexArray(geometry.GetVertexData(), geometry.GetVertexDataSize());
          const indices = api.GetIndexArray(geometry.GetIndexData(), geometry.GetIndexDataSize()).slice();
          const m = placed.flatTransformation;
          const positions = new Float32Array((v.length / 6) * 3);
          for (let k = 0, p = 0; k < v.length; k += 6, p += 3) {
            const [x, y, z] = [v[k], v[k + 1], v[k + 2]];
            // Turned half a turn round y: the model's north (-z of web-ifc's y-up frame) toward +z, glTF's front
            positions[p] = -(m[0] * x + m[4] * y + m[8] * z + m[12]);
            positions[p + 1] = m[1] * x + m[5] * y + m[9] * z + m[13];
            positions[p + 2] = -(m[2] * x + m[6] * y + m[10] * z + m[14]);
          }
          const c = placed.color;
          parts.push({ feature, color: [c.x, c.y, c.z, c.w], positions, indices });
          geometry.delete();
        }
      });
      const site = ids(W.IFCSITE).map((id) => api.GetLine(model, id))[0];
      const [lat, lon] = [degrees(site?.RefLatitude), degrees(site?.RefLongitude)];
      postMessage(
        {
          type: 'model',
          storeys,
          elements,
          parts,
          site: lat !== undefined && lon !== undefined ? { lonLat: [lon, lat], elevation: Number(text(site.RefElevation) ?? 0) } : undefined,
        },
        parts.flatMap((p) => [p.positions.buffer, p.indices.buffer]),
      );
    } else if (data.type === 'properties') {
      const properties = { Attributes: plain(api.GetLine(model, data.id)) };
      const sets = await api.properties.getPropertySets(model, data.id, true);
      for (const set of sets) {
        const values = {};
        for (const p of [...(set.HasProperties ?? []), ...(set.Quantities ?? [])]) {
          const name = text(p.Name);
          if (!name) continue;
          const value = p.NominalValue ?? p.LengthValue ?? p.AreaValue ?? p.VolumeValue ?? p.CountValue ?? p.WeightValue;
          values[name] = text(value);
        }
        properties[text(set.Name) ?? 'Set ' + set.expressID] = values;
      }
      postMessage({ type: 'properties', request: data.request, properties });
    }
  } catch (error) {
    postMessage({ type: 'error', request: data.request, message: String(error?.message ?? error) });
  }
};
`;

/** A part of the model: an element's geometry in one color */
interface Part {
  feature: number;
  color: [number, number, number, number];
  positions: Float32Array;
  indices: Uint32Array;
}

/** A storey's parts as a glTF binary: a primitive per color, each vertex its element (`_BATCHID`) */
export const storeyModel = (parts: readonly Part[]): Uint8Array<ArrayBuffer> => {
  const byColor = new Map<string, Part[]>();

  parts.forEach((p) => {
    const key = p.color.map((c) => c.toFixed(3)).join(',');

    byColor.set(key, [...(byColor.get(key) ?? []), p]);
  });

  const chunks: Uint8Array[] = [];
  const views: { buffer: 0; byteOffset: number; byteLength: number; target: number }[] = [];
  const accessors: Record<string, unknown>[] = [];
  let offset = 0;
  const append = (bytes: Uint8Array, target: number) => {
    views.push({ buffer: 0, byteOffset: offset, byteLength: bytes.byteLength, target });
    chunks.push(bytes);
    offset += Math.ceil(bytes.byteLength / 4) * 4;

    return views.length - 1;
  };
  const groups = [...byColor.values()];
  const primitives = groups.map((group, material) => {
    const count = group.reduce((n, p) => n + p.positions.length / 3, 0);
    const positions = new Float32Array(count * 3);
    const features = new Float32Array(count);
    const indices = new Uint32Array(group.reduce((n, p) => n + p.indices.length, 0));
    let [vertex, index] = [0, 0];

    group.forEach((p) => {
      positions.set(p.positions, vertex * 3);
      features.fill(p.feature, vertex, vertex + p.positions.length / 3);
      p.indices.forEach((i, k) => {
        indices[index + k] = i + vertex;
      });
      vertex += p.positions.length / 3;
      index += p.indices.length;
    });
    accessors.push(
      {
        bufferView: append(new Uint8Array(positions.buffer), 34962),
        componentType: 5126,
        count,
        type: 'VEC3',
        ...bounds([...positions]),
      },
      { bufferView: append(new Uint8Array(features.buffer), 34962), componentType: 5126, count, type: 'SCALAR' },
      {
        bufferView: append(new Uint8Array(indices.buffer), 34963),
        componentType: 5125,
        count: indices.length,
        type: 'SCALAR',
      },
    );

    const at = accessors.length - 3;

    return { attributes: { POSITION: at, _BATCHID: at + 1 }, indices: at + 2, material };
  });
  const bin = new Uint8Array(offset);
  let at = 0;

  chunks.forEach((c) => {
    bin.set(c, at);
    at += Math.ceil(c.byteLength / 4) * 4;
  });

  return glbOf(
    {
      asset: { version: '2.0', generator: 'isard (IFC)' },
      scene: 0,
      scenes: [{ nodes: [0] }],
      nodes: [{ mesh: 0 }],
      meshes: [{ primitives }],
      materials: groups.map((group) => {
        const color = group[0]?.color ?? [0.8, 0.8, 0.8, 1];

        return {
          pbrMetallicRoughness: { baseColorFactor: color, metallicFactor: 0, roughnessFactor: 1 },
          ...(color[3] < 1 && { alphaMode: 'BLEND' }),
          doubleSided: true,
        };
      }),
      accessors,
      bufferViews: views,
      buffers: [{ byteLength: bin.byteLength }],
    },
    bin,
  );
};

/** The answer of the worker to a message */
type Answer =
  | {
      type: 'model';
      storeys: Omit<IfcStorey, 'data'>[];
      elements: (Omit<IfcElement, 'storey'> & { storey: number })[];
      parts: Part[];
      site?: IfcModel['site'];
    }
  | { type: 'properties'; request: number; properties: IfcProperties }
  | { type: 'error'; request?: number; message: string };

/**
 * An IFC file (its URL, or its bytes) read by web-ifc in a worker: its storeys as glTF binaries, its elements, their
 * properties on demand, its site
 */
export const loadIfc = async (source: string | ArrayBuffer, options: IfcOptions = {}): Promise<IfcModel> => {
  const bytes =
    typeof source === 'string'
      ? await fetch(source, options.init).then((r) => {
          if (!r.ok) throw new Error(`isard: ${source}: ${r.status}`);

          return r.arrayBuffer();
        })
      : source;
  const script = URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }));
  const worker = new Worker(script, { type: 'module' });
  const pending = new Map<number, { resolve: (p: IfcProperties) => void; reject: (e: Error) => void }>();
  let request = 0;

  URL.revokeObjectURL(script);

  const opened = await new Promise<Extract<Answer, { type: 'model' }>>((resolve, reject) => {
    worker.onmessage = ({ data }: MessageEvent<Answer>) => {
      if (data.type === 'model') resolve(data);
      if (data.type === 'error' && data.request === undefined) reject(new Error(`isard: IFC: ${data.message}`));
      if (data.type === 'properties') pending.get(data.request)?.resolve(data.properties);
      if (data.type === 'error' && data.request !== undefined) {
        pending.get(data.request)?.reject(new Error(`isard: IFC: ${data.message}`));
      }
      if (data.type !== 'model' && data.request !== undefined) pending.delete(data.request);
    };
    worker.onerror = (e) => reject(new Error(`isard: IFC worker: ${e.message}`));
    worker.postMessage({ type: 'open', base: options.webIfc ?? WEB_IFC, bytes }, [bytes]);
  }).catch((error: unknown) => {
    worker.terminate();
    throw error;
  });

  // The storeys holding elements from the lowest up, the elements outside any in one of their own first (at the
  // lowest storey's elevation)
  const used = new Set(opened.elements.map((e) => e.storey));
  const sorted = opened.storeys.filter((s) => used.has(s.id)).sort((a, b) => a.elevation - b.elevation);
  const outside = opened.elements.some((e) => !sorted.some((s) => s.id === e.storey));
  const site = { id: -1, name: 'Site', elevation: sorted[0]?.elevation ?? 0 };
  const list = [...(outside ? [site] : []), ...sorted];
  const storeyIndex = new Map(list.map((s, i) => [s.id, i]));
  const elements: IfcElement[] = opened.elements.map((e) => ({ ...e, storey: storeyIndex.get(e.storey) ?? 0 }));
  const storeys = list.map((s, i) => ({
    ...s,
    data: storeyModel(opened.parts.filter((p) => elements[p.feature]?.storey === i)),
  }));

  return {
    storeys,
    elements,
    ...(opened.site && { site: opened.site }),
    properties: (element: number) =>
      new Promise((resolve, reject) => {
        const id = elements[element]?.id;

        if (id === undefined) {
          reject(new Error(`isard: IFC: no element ${element}`));

          return;
        }
        request += 1;
        pending.set(request, { resolve, reject });
        worker.postMessage({ type: 'properties', id, request });
      }),
    close: () => {
      worker.terminate();
      pending.forEach(({ reject }) => {
        reject(new Error('isard: IFC model closed'));
      });
      pending.clear();
    },
  };
};
