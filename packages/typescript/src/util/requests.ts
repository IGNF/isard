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

import { absoluteUrl, baseUrl } from './absolute-url.ts';
import { isRecord } from './guards.ts';

/** Rules: a URL prefix (absolute: a host ends with its `/`, so that no longer host's name starts with it) and its headers, the shortest prefix first */
export type HeaderRules = [prefix: string, headers: Record<string, string>][];

/** The rules of the page's requests: headers by prefix, the origins allowed (undefined: any), and the channel the
 * page's workers report their refusals on (the page's own: never another tab's, another iframe's) */
export interface RequestRules {
  headers: HeaderRules;
  origins: string[] | undefined;
  channel: string | undefined;
}

/** What `setAllowedOrigins` takes beyond the origins */
export interface AllowedOriginsOptions {
  /** Called with each request refused (in the page or a worker); by default a warning, once per origin. Kept from
   * the call before when not given */
  onRefused?: (url: string) => void;
}

let rules: RequestRules = { headers: [], origins: undefined, channel: undefined };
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
/** The page: the channel it listens to its workers' reports on, while origins are allowed; a worker: the one it posts
 * them on */
let channel: BroadcastChannel | undefined;
/** The page's channel, named once: its own workers post there */
let channelName: string | undefined;

const publish = (next: RequestRules): void => {
  rules = next;
  listeners.forEach((listener) => {
    listener(rules);
  });
};

/** The page's address and the base its relative URLs resolve against (its `<base>`, as `fetch` resolves them), or a
 * worker's (none in a test) */
const here = (): { base: string; origin: string } | undefined => {
  const at: unknown = Reflect.get(globalThis, 'location');

  return isRecord(at) && 'href' in at && 'origin' in at
    ? { base: baseUrl() ?? String(at.href), origin: String(at.origin) }
    : undefined;
};

/** The origin of a URL against the page (undefined for `data:` and `blob:` URLs, always allowed, or none) */
export const originOf = (url: string | URL): string | undefined => {
  const base = here()?.base;

  if (!URL.canParse(String(url), base)) return undefined;

  const { protocol, origin } = new URL(url, base);

  return protocol === 'data:' || protocol === 'blob:' ? undefined : origin;
};

/** A prefix as the requests' URLs are compared with it: absolute, a host with its `/` (out of a browser too) */
const absolutePrefix = (prefix: string): string => (URL.canParse(prefix) ? new URL(prefix).href : absoluteUrl(prefix));

/**
 * Adds `headers` to every request isard makes to a URL starting with `prefix` (in the page and its workers), or with
 * no headers, stops: `setRequestHeaders('https://data.geopf.fr/private/', { Authorization: 'Bearer …' })`. The
 * server must allow these headers (CORS). For the whole page: every map, the ones to come too. A relative prefix is
 * the page's own (`'/private/'`), and a request asked by a relative URL matches as by its absolute one
 */
export const setRequestHeaders = (prefix: string, headers?: Record<string, string>): void => {
  const from = absolutePrefix(prefix);
  const kept = rules.headers.filter(([p]) => p !== from);

  if (headers && Object.keys(headers).length > 0) {
    // As `fetch` reads them: a value that is not a text written as one, the modules taking texts alone
    kept.push([from, Object.fromEntries(Object.entries(headers).map(([name, value]) => [name, String(value)]))]);
  }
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

  onRefused = allowed ? (options.onRefused ?? onRefused) : warnOnce;
  if (allowed && !channel && typeof BroadcastChannel !== 'undefined') {
    channelName ??= `isard-refused:${crypto.randomUUID()}`;
    channel = new BroadcastChannel(channelName);
    channel.onmessage = (event) => {
      const data: unknown = event.data;

      if (isRecord(data) && typeof data.refused === 'string') onRefused(data.refused);
    };
  }
  if (!allowed) {
    channel?.close();
    channel = undefined;
  }
  publish({ ...rules, origins: allowed, channel: allowed ? channelName : undefined });
};

/** @internal The rules now */
export const requestRules = (): RequestRules => rules;

/** @internal The rules, from the page (a worker's copy); the worker reports its refusals on the page's channel */
export const setRequestRules = (next: RequestRules): void => {
  const reporting = next.origins ? next.channel : undefined;
  const before = rules.origins ? rules.channel : undefined;

  rules = next;
  if (reporting === before) return;
  channel?.close();
  channel = reporting && typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel(reporting) : undefined;

  const posting = channel;

  onRefused = posting ? (url) => posting.postMessage({ refused: url }) : warnOnce;
};

/** @internal Whether the rules ask anything (headers, allowed origins): sent to a new worker only then */
export const hasRules = (next: RequestRules): boolean => next.headers.length > 0 || next.origins !== undefined;

/** @internal Follows the rules (the workers and engines of a map); returns the function that stops */
export const onRequestRules = (listener: (rules: RequestRules) => void): (() => void) => {
  listeners.add(listener);

  return () => listeners.delete(listener);
};

/** @internal The error of a request refused: `isard: <url>: outside the allowed origins` */
export const refusedError = (url: string | URL): Error =>
  new Error(`isard: ${String(url)}: outside the allowed origins (setAllowedOrigins)`);

/** @internal Whether a request may go to `url`; reported when it may not (a report that throws refuses all the same) */
export const allowedUrl = (url: string | URL): boolean => {
  if (!rules.origins) return true;

  const origin = originOf(url);

  if (origin === undefined || rules.origins.includes(origin)) return true;
  try {
    onRefused(String(url));
  } catch (error) {
    console.error(error);
  }

  return false;
};

/** @internal Throws (reported) when a request may not go to `url` */
export const checkUrl = (url: string | URL): void => {
  if (!allowedUrl(url)) throw refusedError(url);
};

/** @internal `init` with the headers of the rules matching `url` (unchanged when none does), the URL already checked */
export const ruleHeaders = (url: string | URL, init: RequestInit = {}): RequestInit => {
  if (rules.headers.length === 0) return init;

  const href = absolutePrefix(String(url));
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

/** @internal `init` for a request to `url`: with the headers of the rules matching it; throws when it may not go
 * there */
export const requestInit = (url: string | URL, init: RequestInit = {}): RequestInit => {
  checkUrl(url);

  return ruleHeaders(url, init);
};

/** What takes the page's request rules for its own requests: an engine, the vector tiles module */
export interface RulesTaker {
  /** `prefixes[i]` with `counts[i]` name and value pairs, in order, flattened into `pairs` */
  setRequestHeaders(prefixes: string[], counts: Uint32Array, pairs: string[]): void;
  /** `check(url)`: false where a request may not go; none for any */
  setUrlCheck(check?: ((url: string) => boolean) | null): void;
}

/** @internal The page's request rules to what makes requests of its own (an engine: raster tiles, tilesets, point
 * clouds; the vector tiles module: the vector tiles and the style's raster images): the headers, the origins allowed */
export const sendRules = (taker: RulesTaker, { headers, origins }: RequestRules): void => {
  taker.setRequestHeaders(
    headers.map(([prefix]) => prefix),
    Uint32Array.from(headers, ([, set]) => Object.keys(set).length),
    headers.flatMap(([, set]) => Object.entries(set).flat()),
  );
  taker.setUrlCheck(origins ? allowedUrl : undefined);
};
