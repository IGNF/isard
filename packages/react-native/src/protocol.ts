/**
 * The messages between the app and the page that holds the map (a WebView, or an iframe on the web), as JSON: the
 * app sends the map's options and layers and calls the map; the page answers the calls and tells what happens on the
 * map. Plain data both ways: a layer's options are JSON (no function of the properties).
 */

/** Where the map looks: center (longitude, latitude), zoom, tilt and heading in degrees */
export interface MapCamera {
  center: [lon: number, lat: number];
  zoom: number;
  pitch: number;
  bearing: number;
}

/** The map's options at its creation, as `GeoMap.create` takes them (plain data only) */
export type MapOptions = Record<string, unknown>;

/** A layer as `map.add` takes it (`type` and its `add…` options), and an id of the app's to keep it by */
export interface MapLayer {
  id: string;
  type: string;
  [option: string]: unknown;
}

/** A feature clicked: its layer's id and its properties */
export interface MapFeature {
  layer: string;
  properties: Record<string, unknown>;
}

/** A click on the map: the screen point (CSS pixels of the view), the position, the feature there if any */
export interface MapClick {
  point: [x: number, y: number];
  lonLat: [lon: number, lat: number] | undefined;
  feature: MapFeature | undefined;
}

/** The calls the app can make on the map: their arguments and what they answer */
export interface MapCalls {
  setCamera: [camera: Partial<MapCamera>];
  easeTo: [camera: Partial<MapCamera>, duration?: number];
  flyTo: [camera: Partial<MapCamera>, duration?: number];
  getCamera: [];
  pickSurface: [point: [x: number, y: number]];
}

export type CallName = keyof MapCalls;

/** From the app to the page */
export type ToPage =
  | { kind: 'init'; options: MapOptions; layers: MapLayer[] }
  | { kind: 'layers'; layers: MapLayer[] }
  | { kind: 'call'; id: number; method: CallName; args: unknown[] }
  /** Any of isard's API: a method of `target` (`'map'`, an object kept, `module:isard/…`), or a class made
   * (`construct`), what it gives back kept as `handle` (see `invoke.ts`) */
  | {
      kind: 'invoke';
      id: number;
      target: string;
      method: string;
      args: unknown[];
      handle?: string;
      construct?: boolean;
      /** A property of `target` read (`'get'`) or set to the first argument (`'set'`), or `target` itself answered
       * (`'value'`), rather than a method called */
      access?: 'get' | 'set' | 'value';
      /** What the call gives back answered as plain data (else null: grids, models stay in the page) */
      answer?: boolean;
    };

/** From the page to the app */
export type ToApp =
  | { kind: 'loaded' }
  | { kind: 'ready' }
  | { kind: 'result'; id: number; value: unknown }
  | { kind: 'failed'; id: number; message: string }
  | { kind: 'click'; click: MapClick }
  | { kind: 'moveend'; camera: MapCamera }
  /** A function the app gave (`{ $callback }`) called, its arguments as plain data */
  | { kind: 'event'; callback: number; args: unknown[] }
  | { kind: 'error'; message: string };

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const CALLS: readonly string[] = ['setCamera', 'easeTo', 'flyTo', 'getCamera', 'pickSurface'] satisfies CallName[];

const isLayer = (value: unknown): value is MapLayer =>
  isRecord(value) && typeof value.id === 'string' && typeof value.type === 'string';

const isLayers = (value: unknown): value is MapLayer[] => Array.isArray(value) && value.every(isLayer);

const isCallName = (value: unknown): value is CallName => typeof value === 'string' && CALLS.includes(value);

/** Whether a value is a message to the app, each kind with its fields */
export const isToApp = (m: unknown): m is ToApp => {
  if (!isRecord(m)) return false;

  switch (m.kind) {
    case 'loaded':
    case 'ready':
      return true;
    case 'result':
      return typeof m.id === 'number';
    case 'failed':
      return typeof m.id === 'number' && typeof m.message === 'string';
    case 'click':
      return isRecord(m.click) && Array.isArray(m.click.point);
    case 'moveend':
      return isRecord(m.camera) && Array.isArray(m.camera.center);
    case 'event':
      return typeof m.callback === 'number' && Array.isArray(m.args);
    case 'error':
      return typeof m.message === 'string';
    default:
      return false;
  }
};

/** Whether a value is a message to the page, each kind with its fields */
export const isToPage = (m: unknown): m is ToPage => {
  if (!isRecord(m)) return false;

  switch (m.kind) {
    case 'init':
      return isRecord(m.options) && isLayers(m.layers);
    case 'layers':
      return isLayers(m.layers);
    case 'call':
      return typeof m.id === 'number' && isCallName(m.method) && Array.isArray(m.args);
    case 'invoke':
      return (
        typeof m.id === 'number' &&
        typeof m.target === 'string' &&
        typeof m.method === 'string' &&
        Array.isArray(m.args) &&
        (m.handle === undefined || typeof m.handle === 'string') &&
        (m.access === undefined || m.access === 'get' || m.access === 'set' || m.access === 'value')
      );
    default:
      return false;
  }
};

/** A message to the app from its text, undefined if it is not one (another script's message, broken JSON) */
export const readToApp = (text: unknown): ToApp | undefined => {
  const message = parse(text);

  return isToApp(message) ? message : undefined;
};

/** A message to the page from its text, undefined if it is not one */
export const readToPage = (text: unknown): ToPage | undefined => {
  const message = parse(text);

  return isToPage(message) ? message : undefined;
};

const parse = (text: unknown): unknown => {
  if (typeof text !== 'string') return text;
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
};

/** A layer's options without its id: what `map.add` takes, and what tells whether it changed */
export const layerSpec = ({ id: _id, ...spec }: MapLayer): Record<string, unknown> & { type: string } => spec;

/** An option read from each feature's properties, as plain data: `{ property: 'height' }`, `default` where a feature has
 * none */
const isPropertyRef = (value: unknown): value is { property: string; default?: unknown } =>
  isRecord(value) &&
  typeof value.property === 'string' &&
  Object.keys(value).every((key) => key === 'property' || key === 'default');

/** A layer's options as `map.add` takes them: an option `{ property, default }` made the function of each feature's
 * properties the TypeScript API takes (a height, a color, a radius from a column), one `{ $js }` the value of its
 * expression (`evaluate`, in the page) */
export const withProperties = (
  spec: Record<string, unknown> & { type: string },
  evaluate?: (code: string) => unknown,
): Record<string, unknown> & { type: string } => ({
  ...Object.fromEntries(
    Object.entries(spec).map(([key, value]) => {
      // An option of the app's own code (`{ $js }`: a function of the properties beyond one of them)
      if (evaluate && isRecord(value) && typeof value.$js === 'string') return [key, evaluate(value.$js)];
      if (key === 'data' || key === 'values' || !isPropertyRef(value)) return [key, value];

      const { property, default: fallback } = value;

      return [key, (properties: Record<string, unknown> | undefined) => properties?.[property] ?? fallback];
    }),
  ),
  type: spec.type,
});

/** What changed between the layers the map has (their options as JSON, by id) and the app's new ones */
export interface LayerPlan {
  /** Not on the map yet */
  add: MapLayer[];
  /** On the map, their data or their values changed only (set again without rebuilding the layer) */
  data: MapLayer[];
  /** On the map, another option changed: built again */
  rebuild: MapLayer[];
  /** No longer in the app's layers */
  remove: string[];
}

/** The plan that brings the map's layers to the app's `next` ones (an id given twice: its last layer kept) */
export const planLayers = (current: ReadonlyMap<string, string>, next: readonly MapLayer[]): LayerPlan => {
  const wanted = new Map(next.map((layer) => [layer.id, layer]));
  const plan: LayerPlan = { add: [], data: [], rebuild: [], remove: [] };

  wanted.forEach((layer, id) => {
    const before = current.get(id);

    if (before === undefined) {
      plan.add.push(layer);

      return;
    }
    if (before === JSON.stringify(layerSpec(layer))) return;

    const parsed = parse(before);
    const { data: _old, values: _oldValues, ...was } = isRecord(parsed) ? parsed : {};
    const { data: _new, values: _newValues, ...now } = layerSpec(layer);

    (JSON.stringify(was) === JSON.stringify(now) ? plan.data : plan.rebuild).push(layer);
  });
  current.forEach((_, id) => {
    if (!wanted.has(id)) plan.remove.push(id);
  });

  return plan;
};
