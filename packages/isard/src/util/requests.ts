/**
 * The page's rules for every request isard makes, from the page, its workers (vector tiles, 3D Tiles and point clouds)
 * and its engine (raster tiles, tilesets):
 *
 * - headers added by URL prefix: an access token for private sources (a Géoplateforme private stream, a server behind
 *   single sign-on), `setRequestHeaders(prefix, headers)`, again with a new token when it is renewed. The rules of a
 *   URL are merged, the longest prefix last (it wins);
 * - the origins requests may go to, on a closed network: `setAllowedOrigins(origins)`, any other refused before it
 *   goes out and reported.
 */

import { isRecord } from './guards.ts';

/** Rules: a URL prefix and its headers, the shortest prefix first */
export type HeaderRules = [prefix: string, headers: Record<string, string>][];

/** The rules of the page's requests: headers by prefix, and the origins allowed (undefined: any) */
export interface RequestRules {
  headers: HeaderRules;
  origins: string[] | undefined;
}

/** What `setAllowedOrigins` takes beyond the origins */
export interface AllowedOriginsOptions {
  /** Called with each request refused (in the page or a worker); by default a warning, once per origin */
  onRefused?: (url: string) => void;
}

/** The channel the workers report their refused requests on */
const CHANNEL = 'isard-refused';

let rules: RequestRules = { headers: [], origins: undefined };
const listeners = new Set<(rules: RequestRules) => void>();
/** Origins already warned about (the default report) */
const warned = new Set<string>();

const warnOnce = (url: string): void => {
  const origin = originOf(url) ?? url;

  if (warned.has(origin)) return;
  warned.add(origin);
  console.warn(`isard: ${url} refused: ${origin} is not among the allowed origins (setAllowedOrigins)`);
};

let onRefused: (url: string) => void = warnOnce;
/** In the page: the workers' reports, listened to while origins are allowed */
let channel: BroadcastChannel | undefined;

const publish = (next: RequestRules): void => {
  rules = next;
  listeners.forEach((listener) => {
    listener(rules);
  });
};

/** The page's address, or a worker's (none in a test) */
const here = (): { href: string; origin: string } | undefined => {
  const at: unknown = Reflect.get(globalThis, 'location');

  return typeof at === 'object' && at !== null && 'href' in at && 'origin' in at
    ? { href: String(at.href), origin: String(at.origin) }
    : undefined;
};

/** The origin of a URL against the page (undefined for `data:` and `blob:` URLs, always allowed, or none) */
const originOf = (url: string | URL): string | undefined => {
  const base = here()?.href;

  if (!URL.canParse(String(url), base)) return undefined;

  const { protocol, origin } = new URL(url, base);

  return protocol === 'data:' || protocol === 'blob:' ? undefined : origin;
};

/**
 * Adds `headers` to every request isard makes to a URL starting with `prefix` (in the page and its workers), or with
 * no headers, stops: `setRequestHeaders('https://data.geopf.fr/private/', { Authorization: 'Bearer …' })`. The
 * server must allow these headers (CORS). For the whole page: every map, the ones to come too
 */
export const setRequestHeaders = (prefix: string, headers?: Record<string, string>): void => {
  const kept = rules.headers.filter(([p]) => p !== prefix);

  if (headers && Object.keys(headers).length > 0) kept.push([prefix, { ...headers }]);
  kept.sort(([p], [q]) => p.length - q.length);
  publish({ ...rules, headers: kept });
};

/**
 * On a closed network: isard's requests go only to these origins (`'https://tiles.example.mil'`) and the page's own,
 * any other refused before it goes out (its tile or layer left empty) and reported, `onRefused` (by default a
 * warning, once per origin); without origins, any again. `data:` and `blob:` URLs are always allowed. For the whole
 * page: every map, the ones to come too, their workers and engines. A strict Content Security Policy (`connect-src`)
 * is the browser's own lock beside it, for the rest of the page.
 */
export const setAllowedOrigins = (origins?: readonly string[], options: AllowedOriginsOptions = {}): void => {
  const origin = here()?.origin;
  const page = origin === undefined || origin === 'null' ? [] : [origin];
  const allowed = origins && [...new Set([...page, ...origins.map((o) => new URL(o).origin)])];

  onRefused = options.onRefused ?? warnOnce;
  channel?.close();
  channel = undefined;
  if (allowed && typeof BroadcastChannel !== 'undefined') {
    channel = new BroadcastChannel(CHANNEL);
    channel.onmessage = (event) => {
      const data: unknown = event.data;

      if (isRecord(data) && typeof data.refused === 'string') onRefused(data.refused);
    };
  }
  publish({ ...rules, origins: allowed });
};

/** @internal The rules now */
export const requestRules = (): RequestRules => rules;

/** @internal The rules, from the page (a worker's copy); the worker reports its refusals to the page */
export const setRequestRules = (next: RequestRules): void => {
  rules = next;
  if (!channel && next.origins && typeof BroadcastChannel !== 'undefined') {
    const posting = new BroadcastChannel(CHANNEL);

    channel = posting;
    onRefused = (url) => posting.postMessage({ refused: url });
  }
};

/** @internal Follows the rules (the workers and engines of a map); returns the function that stops */
export const onRequestRules = (listener: (rules: RequestRules) => void): (() => void) => {
  listeners.add(listener);

  return () => listeners.delete(listener);
};

/** @internal The error of a request refused: `isard: <url>: outside the allowed origins` */
export const refusedError = (url: string | URL): Error =>
  new Error(`isard: ${String(url)}: outside the allowed origins (setAllowedOrigins)`);

/** @internal Whether a request may go to `url`; reported when it may not */
export const allowedUrl = (url: string | URL): boolean => {
  if (!rules.origins) return true;

  const origin = originOf(url);

  if (origin === undefined || rules.origins.includes(origin)) return true;
  onRefused(String(url));

  return false;
};

/** @internal Throws (reported) when a request may not go to `url` */
export const checkUrl = (url: string | URL): void => {
  if (!allowedUrl(url)) throw refusedError(url);
};

/** @internal `init` for a request to `url`: with the headers of the rules matching it (unchanged when none does);
 * throws when it may not go there */
export const requestInit = (url: string | URL, init: RequestInit = {}): RequestInit => {
  checkUrl(url);

  const href = String(url);
  const matching = rules.headers.filter(([prefix]) => href.startsWith(prefix));

  if (matching.length === 0) return init;

  const headers = new Headers(init.headers);

  matching.forEach(([, set]) => {
    Object.entries(set).forEach(([name, value]) => {
      headers.set(name, value);
    });
  });

  return { ...init, headers };
};
