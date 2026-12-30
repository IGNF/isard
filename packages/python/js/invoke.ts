/**
 * isard's API called from out of the page (`invoke` messages): a method of the map, of an object an earlier call gave
 * (kept under a handle's name), or of one of isard's entry points, or one of its classes made (`construct`). The
 * arguments are JSON with references in it: `{ $handle }` an object kept (`'map'`: the map), `{ $date }` a date,
 * `{ $bytes }` bytes (base64: a file the app read),
 * `{ $isard }` one of isard's exports (`'isStreet'`, `'OPENFREEMAP_STYLES.liberty'`,
 * `'isard/geoplateforme:batiments3d'`), `{ $js }` a JavaScript expression (the app's own code: a filter, a callback),
 * `{ $callback }` a function telling the app of its calls, `{ property, default }` a function of a feature's
 * properties. What the call gives back is kept under `handle` and answered as plain data.
 */
import * as map from 'isard';
import * as ui from 'isard/ui';

/** What Python names in one place, the map's entry and the widgets' (`m.new("Marker")`) */
const isard = { ...map, ...ui };

/** A JavaScript expression of the app's (`{ $js }`), `isard` and `map` in its scope */
export const evaluate = (code: string, map: unknown): unknown =>
  new Function('isard', 'map', `return (${code});`)(isard, map);

/** isard's entry points, loaded when a call asks for one */
const MODULES: Record<string, () => Promise<object>> = {
  isard: async () => isard,
  'isard/ui': async () => ui,
  'isard/geoplateforme': () => import('isard/geoplateforme'),
  'isard/formats': () => import('isard/formats'),
  'isard/projections': () => import('isard/projections'),
  'isard/military': () => import('isard/military'),
  // milsymbol (MIT) as the provider `isard/military`'s symbols are drawn by: `{ $isard: 'milsymbol:provider' }`
  milsymbol: async () => {
    const [{ default: milsymbol }, { milsymbolProvider }] = await Promise.all([
      import('milsymbol'),
      import('isard/military'),
    ]);

    return { provider: milsymbolProvider(milsymbol) };
  },
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** Levels of arrays and objects an answer may have: a FeatureCollection's MultiPolygon in a GeometryCollection has
 * eleven. More are taken for an object that contains itself */
const MAX_DEPTH = 32;

/** A value as plain data, to answer the app: numbers, strings, arrays and plain objects; an instance of a class (a
 * layer, a map) and a function leave null. Past `MAX_DEPTH` levels, an error */
export const plain = (value: unknown, depth = 0): unknown => {
  if (value === null || ['string', 'number', 'boolean'].includes(typeof value)) return value;
  if (ArrayBuffer.isView(value) && !(value instanceof DataView))
    return Array.from(value as unknown as ArrayLike<number>);
  if (depth > MAX_DEPTH) throw new Error(`isard: an answer nested more than ${MAX_DEPTH} levels deep`);
  if (Array.isArray(value)) return value.map((v) => plain(v, depth + 1));
  if (!isRecord(value)) return null;

  const proto = Object.getPrototypeOf(value);

  if (proto !== Object.prototype && proto !== null) return null;

  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, plain(v, depth + 1)]));
};

/** An export of an entry point by its path: `'isStreet'`, `'OPENFREEMAP_STYLES.liberty'`, `'isard/formats:parseKlv'`; an
 * error when there is none */
const exported = async (path: string): Promise<unknown> => {
  const [module, name] = path.includes(':') ? path.split(':', 2) : ['isard', path];
  const load = MODULES[module ?? 'isard'];

  if (!load) throw new Error(`isard: no entry point ${module}`);

  const found = (name ?? '')
    .split('.')
    .reduce<unknown>(
      (at, key) => (isRecord(at) || typeof at === 'object' ? Reflect.get(Object(at), key) : undefined),
      await load(),
    );

  if (found === undefined) throw new Error(`isard: no export ${path}`);

  return found;
};

/** The calls of the app, run one after the other (a call reads what an earlier one kept) */
export class Invoker {
  private readonly handles = new Map<string, unknown>();
  private queue: Promise<unknown> = Promise.resolve();
  /** What `whenIdle` gave, by handle: over once the map is idle */
  private readonly idle = new Map<string, Promise<unknown>>();

  /** `event`: a `{ $callback }` function called, its arguments as plain data */
  constructor(
    map: object,
    private readonly event: (callback: number, args: unknown[]) => void,
  ) {
    this.handles.set('map', map);
  }

  /** The references of a JSON value made the values they name */
  async resolve(value: unknown, key?: string): Promise<unknown> {
    // A layer's data and values as they are (large, and what is in them is data), unless a reference itself (a model's
    // bytes, a handle)
    if (
      (key === 'data' || key === 'values') &&
      !(isRecord(value) && Object.keys(value).some((k) => k.startsWith('$')))
    ) {
      return value;
    }
    if (Array.isArray(value)) return Promise.all(value.map((v) => this.resolve(v)));
    if (!isRecord(value)) return value;
    if (typeof value.$handle === 'string') {
      if (!this.handles.has(value.$handle)) throw new Error(`isard: nothing kept as ${value.$handle}`);

      return this.handles.get(value.$handle);
    }
    if (typeof value.$date === 'string') return new Date(value.$date);
    if (typeof value.$bytes === 'string') return Uint8Array.from(atob(value.$bytes), (c) => c.charCodeAt(0));
    if (typeof value.$isard === 'string') return exported(value.$isard);
    if (typeof value.$js === 'string') {
      // The app's own code, with isard and the map in its scope
      return evaluate(value.$js, this.handles.get('map'));
    }
    if (typeof value.$callback === 'number') {
      const callback = value.$callback;

      return (...args: unknown[]) =>
        this.event(
          callback,
          args.map((a) => plain(a)),
        );
    }
    if (typeof value.property === 'string' && Object.keys(value).every((k) => k === 'property' || k === 'default')) {
      const { property, default: fallback } = value;

      return (properties: Record<string, unknown> | undefined) => properties?.[property] ?? fallback;
    }

    const entries = await Promise.all(Object.entries(value).map(async ([k, v]) => [k, await this.resolve(v, k)]));

    return Object.fromEntries(entries);
  }

  /** Runs a call after those before it: what it gives back kept under `handle`, answered as plain data. A promise is
   * waited for before the next call, which may need what it loads (a projection's grids), but for `whenIdle`'s: it loads
   * nothing, and a map that plays a video is never idle. Only the calls on what it gives wait for it. With `answer`
   * false, what the call gives is kept but not made plain data: undefined is answered */
  run(call: {
    target: string;
    method: string;
    args: unknown[];
    handle?: string;
    construct?: boolean;
    access?: 'get' | 'set' | 'value';
    answer?: boolean;
  }): Promise<unknown> {
    const answered = (value: unknown) => (call.answer === false ? undefined : plain(value));
    const idle = this.idle.get(call.target);
    const done = Promise.all([this.queue, idle]).then(async () => {
      const target = call.target.startsWith('module:')
        ? await MODULES[call.target.slice('module:'.length)]?.()
        : this.handles.get(call.target);

      // What a call gave, undefined included (an elevation out of the relief)
      if (call.access === 'value' && this.handles.has(call.target)) return answered(target);
      if (target === undefined) throw new Error(`isard: nothing kept as ${call.target}`);
      // A property read (kept as the handle), or set to the first argument
      if (call.access) {
        const value =
          call.access === 'get'
            ? Reflect.get(Object(target), call.method)
            : Reflect.set(Object(target), call.method, await this.resolve(call.args[0]));

        if (call.handle) this.handles.set(call.handle, value);

        return answered(value);
      }

      const member: unknown = Reflect.get(Object(target), call.method);

      if (typeof member !== 'function') throw new Error(`isard: ${call.target} has no ${call.method}`);

      const args = await Promise.all(call.args.map((a) => this.resolve(a)));
      const result: unknown = await (call.construct
        ? Reflect.construct(member, args)
        : Reflect.apply(member, target, args));

      if (call.handle) this.handles.set(call.handle, result);

      return answered(result);
    });

    // A failed call does not stop the next ones
    const settled = done.catch(() => undefined);

    if (call.method !== 'whenIdle' && !idle) this.queue = settled;
    else if (call.handle) this.idle.set(call.handle, settled);

    return done;
  }
}
