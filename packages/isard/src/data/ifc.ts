/**
 * IFC models (the BIM tools' own format: Revit, ArchiCAD, Tekla, Allplan, Bonsai…) read by web-ifc (ThatOpen,
 * MPL-2.0) in a worker of their own, web-ifc fetched on first use from a CDN (or a folder of yours): the model's
 * storeys and elements at once, each storey's geometry when asked (a glTF binary for `map.addModels({ data })`, each
 * element a feature of it, picked by the map: `hit.index` is the element's), the elements' properties on demand, and
 * where the model stands (its map conversion in a projected CRS, else its site's latitude and longitude).
 */

import { bounds, glbOf } from '../util/gltf.ts';
import { getCrs } from './crs.ts';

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
  /** Its storey in `IfcModel.storeys` */
  storey: number;
}

/** A storey of the model: its elements, its geometry when asked */
export interface IfcStorey {
  id: number;
  name: string;
  /** Metres above the model's origin */
  elevation: number;
  /** Its elements (`IfcModel.elements`' indices) */
  elements: number[];
  /**
   * Its elements' geometry as a glTF binary (their features: `IfcModel.elements`' indices) in the model's frame: y up,
   * its north toward +z (`IfcModel.place.heading` turns it), its origin at the model's; meshed in the worker on the
   * first call (a large model's storeys one at a time, those in view only)
   */
  load(): Promise<Uint8Array<ArrayBuffer>>;
}

/** An element's properties: its attributes, then its property and quantity sets, by name */
export type IfcProperties = Record<string, Record<string, string | number | boolean | null>>;

/** Where a model stands: its origin's position and height, the way its north faces */
export interface IfcPlace {
  lonLat: [number, number];
  /** Metres above the sea (its map conversion's height, its site's `RefElevation`) */
  elevation: number;
  /** Degrees clockwise from the north of the model's north (an instance's `heading`) */
  heading: number;
  /** How it is known: its map conversion (exact, `crs` its projected CRS), or its site's latitude and longitude */
  from: 'map' | 'site';
  crs?: string;
}

export interface IfcModel {
  /** Its storeys from the lowest up, elements outside any storey (the site's) in one of their own at the start */
  storeys: IfcStorey[];
  /** Its elements, the features of the storeys' models */
  elements: IfcElement[];
  /** Where it stands, if the file says (`IfcMapConversion` in a CRS isard knows, else `IfcSite`'s position) */
  place?: IfcPlace;
  /** An element's properties, read from the file kept open in the worker */
  properties(element: number): Promise<IfcProperties>;
  /** Closes the file and its worker */
  close(): void;
}

/**
 * The worker's code: web-ifc imported from `base`, the file opened; its storeys, its elements (the spatial structure's
 * products) and what places it (its map conversion, its site, its true north) given at once, a storey's meshes when
 * asked (positions put in the model's frame, colors), the properties asked for
 */
const WORKER = `
let api, model, W;
const text = (v) => (v && typeof v.value !== 'undefined' ? v.value : null);
const degrees = (v) => {
  const parts = text(v);
  if (!Array.isArray(parts)) return undefined;
  const [d = 0, m = 0, s = 0, u = 0] = parts.map((p) => text(p) ?? p);
  return d + m / 60 + s / 3600 + u / 3600e6;
};
const plain = (line) => Object.fromEntries(
  Object.entries(line ?? {})
    // Values, not references to other lines (type 5) nor lists
    .filter(([k, v]) => v && typeof v === 'object' && 'value' in v && v.type !== 5 && typeof v.value !== 'object' && k !== 'expressID')
    .map(([k, v]) => [k, v.value]),
);
const ids = (type) => { const v = api.GetLineIDsWithType(model, type); return Array.from({ length: v.size() }, (_, i) => v.get(i)); };
const line = (ref) => (ref && ref.value !== undefined ? api.GetLine(model, ref.value) : undefined);
// The spatial structure's containers, and the products drawn by no element of their own (the site is one when it has
// a shape: its terrain)
const SPATIAL = new Set(['IFCPROJECT', 'IFCBUILDING', 'IFCBUILDINGSTOREY', 'IFCSPACE', 'IFCOPENINGELEMENT']);
const PREFIXES = { EXA: 1e18, PETA: 1e15, TERA: 1e12, GIGA: 1e9, MEGA: 1e6, KILO: 1e3, HECTO: 100, DECA: 10, DECI: 0.1, CENTI: 0.01, MILLI: 0.001, MICRO: 1e-6 };
/** Metres per length unit of the project */
const unitScale = () => {
  const project = ids(W.IFCPROJECT).map((id) => api.GetLine(model, id))[0];
  const units = line(project?.UnitsInContext)?.Units ?? [];
  for (const ref of units) {
    const unit = line(ref);
    if (text(unit?.UnitType) !== 'LENGTHUNIT') continue;
    if (unit.Prefix !== undefined || text(unit.Name) === 'METRE') return PREFIXES[text(unit.Prefix)] ?? 1;
    // A conversion-based unit (the foot): its factor, in metres when its unit is
    const factor = line(unit.ConversionFactor);
    const value = Number(text(factor?.ValueComponent) ?? NaN);
    if (Number.isFinite(value)) return value * (PREFIXES[text(line(factor?.UnitComponent)?.Prefix)] ?? 1);
  }
  return 1;
};
onmessage = async ({ data }) => {
  try {
    if (data.type === 'open') {
      W = await import(data.base + 'web-ifc-api.js');
      api = new W.IfcAPI();
      api.SetWasmPath(data.base, true);
      await api.Init();
      model = api.OpenModel(new Uint8Array(data.bytes), { COORDINATE_TO_ORIGIN: true });
      const storeys = ids(W.IFCBUILDINGSTOREY).map((id) => {
        const l = api.GetLine(model, id);
        return { id, name: text(l.Name) ?? '', elevation: Number(text(l.Elevation) ?? 0) * unitScale() };
      });
      // The products of the spatial structure and their storeys
      const elements = [];
      const walk = (node, storey) => {
        const type = String(node.type);
        const here = type.toUpperCase() === 'IFCBUILDINGSTOREY' ? node.expressID : storey;
        const drawn = type.toUpperCase() !== 'IFCSITE' || api.GetLine(model, node.expressID)?.Representation;
        if (!SPATIAL.has(type.toUpperCase()) && drawn) {
          elements.push({ id: node.expressID, type, name: text(api.GetLine(model, node.expressID)?.Name) ?? '', storey: here ?? -1 });
        }
        (node.children ?? []).forEach((c) => walk(c, here));
      };
      walk(await api.properties.getSpatialStructure(model), undefined);
      // What places it: the shift web-ifc made to bring it near the origin (metres, its y-up frame), the map
      // conversion and its CRS, the site's latitude and longitude, the true north
      const shift = api.GetCoordinationMatrix(model).slice(12, 15);
      const conversion = ids(W.IFCMAPCONVERSION).map((id) => api.GetLine(model, id))[0];
      const site = ids(W.IFCSITE).map((id) => api.GetLine(model, id))[0];
      const north = ids(W.IFCGEOMETRICREPRESENTATIONCONTEXT)
        .map((id) => line(api.GetLine(model, id).TrueNorth))
        .find((d) => d)?.DirectionRatios?.map((r) => text(r) ?? r);
      const [lat, lon] = [degrees(site?.RefLatitude), degrees(site?.RefLongitude)];
      postMessage({
        type: 'model',
        storeys,
        elements,
        place: {
          shift,
          unit: unitScale(),
          ...(conversion && {
            map: ['Eastings', 'Northings', 'OrthogonalHeight', 'XAxisAbscissa', 'XAxisOrdinate', 'Scale'].map((k) => Number(text(conversion[k]) ?? (k === 'Scale' || k === 'XAxisAbscissa' ? 1 : 0))),
            crs: text(line(conversion.TargetCRS)?.Name),
          }),
          ...(lat !== undefined && lon !== undefined && { site: [lon, lat, Number(text(site.RefElevation) ?? 0) * unitScale()] }),
          ...(north && { north }),
        },
      });
    } else if (data.type === 'storey') {
      const parts = [];
      const feature = new Map(data.ids.map((id, i) => [id, data.features[i]]));
      // web-ifc 0.0.78's browser build takes three arguments where its API passes four: called directly then
      const stream = (callback) => {
        try {
          api.StreamMeshes(model, data.ids, callback);
        } catch (error) {
          if (!/arguments/.test(String(error))) throw error;
          api.wasmModule.StreamMeshes(model, data.ids, callback);
        }
      };
      stream((mesh) => {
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
          parts.push({ feature: feature.get(mesh.expressID) ?? 0, color: [c.x, c.y, c.z, c.w], positions, indices });
          geometry.delete();
        }
      });
      postMessage({ type: 'storey', request: data.request, parts }, parts.flatMap((p) => [p.positions.buffer, p.indices.buffer]));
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

/** What places a model, as the worker reads it: web-ifc's shift of it (metres, its y-up frame), its project's metres
 * per unit, its map conversion (eastings, northings, height, x axis' abscissa and ordinate, scale) and its CRS, its
 * site's longitude, latitude and elevation, its true north (in its plan) */
export interface IfcPlacing {
  shift: number[];
  unit: number;
  map?: number[];
  crs?: string | null;
  site?: [number, number, number];
  north?: number[];
}

/** Degrees clockwise from the north of the true north to (x, y) in a plan whose y would be north */
const bearingOf = (x: number, y: number): number => (Math.atan2(x, y) * 180) / Math.PI;

/**
 * Where a model's origin (its glTF's) stands: by its map conversion when its CRS is known (the origin in the file's
 * frame, before web-ifc's shift, taken to the map's eastings and northings, then to longitude and latitude; its north
 * turned by the conversion's x axis and the grid's convergence there), else by its site's latitude and longitude
 * turned by its true north
 */
export const placeIfc = ({ shift, unit, map, crs, site, north }: IfcPlacing): IfcPlace | undefined => {
  // The origin in the file's frame (metres, z up): web-ifc's y-up shift undone
  const [sx = 0, sy = 0, sz = 0] = shift;
  const [x, y, z] = [-sx, sz, -sy];

  if (map && crs) {
    const projection = (() => {
      try {
        return getCrs(crs);
      } catch {
        return undefined;
      }
    })();
    const [e = 0, n = 0, h = 0, ax = 1, ay = 0, scale = 1] = map;

    if (projection) {
      const length = Math.hypot(ax, ay) || 1;
      const [a, b] = [ax / length, ay / length];
      // The conversion's scale takes the project's units to the map's; the geometry is in metres already
      const k = scale / unit;
      const [east, northing] = [e + k * (a * x - b * y), n + k * (b * x + a * y)];
      const [lon = 0, lat = 0] = projection.inverse([east, northing]);
      const [lon2 = 0, lat2 = 0] = projection.inverse([east, northing + 100]);
      // The grid's north from the true north there, and the file's north (its y) from the grid's
      const convergence = bearingOf((lon2 - lon) * Math.cos((lat * Math.PI) / 180), lat2 - lat);

      return {
        lonLat: [lon, lat],
        elevation: h + k * z,
        heading: bearingOf(-b, a) + convergence,
        from: 'map',
        crs,
      };
    }
  }
  if (!site) return undefined;

  // The true north in the plan: the plan's y turned from it the other way
  const [nx = 0, ny = 1] = north ?? [];
  const heading = -bearingOf(nx, ny);
  const [lon, lat, elevation] = site;
  // The origin's offset from the site's (metres, the plan turned to the north)
  const turn = (heading * Math.PI) / 180;
  const [east, northing] = [x * Math.cos(turn) + y * Math.sin(turn), -x * Math.sin(turn) + y * Math.cos(turn)];

  return {
    lonLat: [lon + east / (111320 * Math.cos((lat * Math.PI) / 180)), lat + northing / 111320],
    elevation: elevation + z,
    heading,
    from: 'site',
  };
};

/** The answer of the worker to a message */
type Answer =
  | { type: 'model'; storeys: Omit<IfcStorey, 'elements' | 'load'>[]; elements: IfcElement[]; place: IfcPlacing }
  | { type: 'storey'; request: number; parts: Part[] }
  | { type: 'properties'; request: number; properties: IfcProperties }
  | { type: 'error'; request?: number; message: string };

/**
 * An IFC file (its URL, or its bytes) opened by web-ifc in a worker: its storeys and elements, each storey's geometry
 * when asked, the elements' properties on demand, where it stands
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
  /** The answers awaited, by request */
  const pending = new Map<number, { resolve: (answer: Answer) => void; reject: (e: Error) => void }>();
  let request = 0;
  const ask = <A extends Answer>(message: Record<string, unknown>): Promise<A> =>
    new Promise((resolve, reject) => {
      request += 1;
      pending.set(request, { resolve: (answer) => resolve(answer as A), reject });
      worker.postMessage({ ...message, request });
    });

  URL.revokeObjectURL(script);

  const opened = await new Promise<Extract<Answer, { type: 'model' }>>((resolve, reject) => {
    worker.onmessage = ({ data }: MessageEvent<Answer>) => {
      if (data.type === 'model') resolve(data);
      else if (data.request === undefined)
        reject(new Error(`isard: IFC: ${data.type === 'error' ? data.message : ''}`));
      else {
        const waiting = pending.get(data.request);

        pending.delete(data.request);
        if (data.type === 'error') waiting?.reject(new Error(`isard: IFC: ${data.message}`));
        else waiting?.resolve(data);
      }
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
  const list = [...(outside ? [{ id: -1, name: 'Site', elevation: sorted[0]?.elevation ?? 0 }] : []), ...sorted];
  const storeyIndex = new Map(list.map((s, i) => [s.id, i]));
  const elements: IfcElement[] = opened.elements.map((e) => ({ ...e, storey: storeyIndex.get(e.storey) ?? 0 }));
  const storeys: IfcStorey[] = list.map((s, i) => {
    const members = elements.flatMap((e, k) => (e.storey === i ? [k] : []));
    let loaded: Promise<Uint8Array<ArrayBuffer>> | undefined;

    return {
      ...s,
      elements: members,
      load: () => {
        loaded ??= ask<Extract<Answer, { type: 'storey' }>>({
          type: 'storey',
          ids: members.map((k) => elements[k]?.id ?? 0),
          features: members,
        }).then(({ parts }) => storeyModel(parts));

        return loaded;
      },
    };
  });
  const place = placeIfc(opened.place);

  return {
    storeys,
    elements,
    ...(place && { place }),
    properties: (element: number) => {
      const id = elements[element]?.id;

      if (id === undefined) return Promise.reject(new Error(`isard: IFC: no element ${element}`));

      return ask<Extract<Answer, { type: 'properties' }>>({ type: 'properties', id }).then((a) => a.properties);
    },
    close: () => {
      worker.terminate();
      pending.forEach(({ reject }) => {
        reject(new Error('isard: IFC model closed'));
      });
      pending.clear();
    },
  };
};
