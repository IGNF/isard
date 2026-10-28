/**
 * isard's whole API from the app, as the Python package has it: `map.current.api.vectorTiles({ style })` runs in the
 * page and gives an `IsardObject`, the handle of what it gave, whose methods are called the same way
 * (`tiles.vectors({ roofs: 'generated' })`). The calls are messages sent in order; `valueOf(handle)` waits for what a
 * call gave as plain data. The arguments: plain data, handles, the app's functions (called back with plain data),
 * `Date`s, bytes, and references made by `ref` (an export of isard), `js` (an expression run in the page) and `prop`
 * (a function of each feature's properties).
 */

import type { METHODS } from './methods.ts';

/** An object of the page: a method called gives the handle of what it gave. Its methods are isard's names (`METHODS`,
 * from its declarations): a misspelt one is a type error */
export type IsardObject = { readonly [K in (typeof METHODS)[number]]: (...args: unknown[]) => IsardObject };

/** One of isard's exports: `ref('isStreet')`, `ref('OPENFREEMAP_STYLES.liberty')`, `ref('isard/geoplateforme:…')` */
export const ref = (path: string) => ({ $isard: path });

/** A JavaScript expression run in the page, `isard` and `map` in its scope: a filter of style layers, a callback that
 * runs at each frame */
export const js = (code: string) => ({ $js: code });

/** An option read from each feature's properties: `height: prop('hauteur', 6)` */
export const prop = (property: string, fallback?: unknown) =>
  fallback === undefined ? { property } : { property, default: fallback };

/** What an `invoke` asks of the page, as the bridge sends it */
export interface Invoke {
  target: string;
  method: string;
  args: unknown[];
  construct?: boolean;
  access?: 'get' | 'set' | 'value';
}

/** The handles' names, by handle (a Proxy has no field of its own) */
const names = new WeakMap<object, string>();

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** Bytes as base64, for the page (`{ $bytes }`) */
const base64 = (bytes: Uint8Array): string => {
  let text = '';

  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));

  return btoa(text);
};

/** The app's side of the calls: the handles made, the values sent as the page reads them */
export class IsardApi {
  private handles = 0;

  /** `send`: an invoke sent, its handle's name given, answering what it gave when asked (`answer`);
   * `callback`: a function of the app kept, its number for the page */
  constructor(
    private readonly send: (call: Invoke & { handle: string; answer: boolean }) => Promise<unknown>,
    private readonly callback: (fn: (...args: unknown[]) => unknown) => number,
  ) {}

  /** The handle of an object of the page, by name (`'map'`, `'module:isard'`) */
  object(name: string): IsardObject {
    const target: Record<string, unknown> = {};
    const proxy = new Proxy(target, {
      get: (_, method) => {
        // Not a thenable: a handle awaited is itself, not a call
        if (typeof method !== 'string' || method === 'then') return undefined;

        return (...args: unknown[]) => this.invoke({ target: name, method, args });
      },
    }) as IsardObject;

    names.set(proxy, name);

    return proxy;
  }

  /** A call sent: the handle of what it gives */
  invoke(call: Invoke): IsardObject {
    const handle = `r${++this.handles}`;

    void this.send({ ...call, args: call.args.map((a) => this.plain(a)), handle, answer: false }).catch(
      () => undefined,
    );

    return this.object(handle);
  }

  /** What a handle's call gave, as plain data */
  valueOf(object: IsardObject): Promise<unknown> {
    const name = names.get(object);

    if (!name) return Promise.reject(new Error('isard: not an object of the page'));

    return this.send({ target: name, method: '', args: [], access: 'value', handle: '', answer: true });
  }

  /** A property of an object of the page, as a handle */
  get(object: IsardObject, property: string): IsardObject {
    return this.invoke({ target: names.get(object) ?? '', method: property, args: [], access: 'get' });
  }

  /** Sets a property of an object of the page */
  set(object: IsardObject, property: string, value: unknown): void {
    this.invoke({ target: names.get(object) ?? '', method: property, args: [value], access: 'set' });
  }

  /** A value as the page reads it */
  plain(value: unknown): unknown {
    // The app's function, called back by the page
    if (typeof value === 'function')
      return { $callback: this.callback((...args) => Reflect.apply(value, undefined, args)) };
    if (value instanceof Date) return { $date: value.toISOString() };
    if (value instanceof ArrayBuffer) return { $bytes: base64(new Uint8Array(value)) };
    if (value instanceof Uint8Array) return { $bytes: base64(value) };
    if (Array.isArray(value)) return value.map((v) => this.plain(v));
    if (!isRecord(value)) return value;

    const name = names.get(value);

    if (name) return { $handle: name };

    // A layer's data as it is (GeoJSON), unless bytes or a handle
    return Object.fromEntries(
      Object.entries(value).map(([k, v]) => [k, k === 'data' && isRecord(v) && !names.has(v) ? v : this.plain(v)]),
    );
  }
}
