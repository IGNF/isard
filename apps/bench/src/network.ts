/**
 * The page's downloads in flight, for an engine that does not say when it has nothing left to load (Horizon keeps its
 * requests in a variable of its own module). Counts the XMLHttpRequests and fetches of the main thread, from the
 * page's start (import this module before the engine's), and those its workers tell on the `bench-network` channel
 * (`horizon-worker.js`).
 */

/** Requests sent and not yet answered */
let inFlight = 0;
/** When the last request ended, ms (performance.now) */
let lastEnd = 0;
/** URLs of the requests answered, for an engine's first image */
const answered: string[] = [];

const ended = (url: string): void => {
  inFlight -= 1;
  lastEnd = performance.now();
  answered.push(url);
};

new BroadcastChannel('bench-network').onmessage = ({ data }: MessageEvent<{ started?: string; ended?: string }>) => {
  if (data.started !== undefined) inFlight += 1;
  if (data.ended !== undefined) ended(data.ended);
};

const send = XMLHttpRequest.prototype.send;
const open = XMLHttpRequest.prototype.open;
const urls = new WeakMap<XMLHttpRequest, string>();

XMLHttpRequest.prototype.open = function (this: XMLHttpRequest, method: string, url: string | URL, ...rest: unknown[]) {
  urls.set(this, String(url));
  Reflect.apply(open, this, [method, url, ...rest]);
};
XMLHttpRequest.prototype.send = function (this: XMLHttpRequest, body?: Document | XMLHttpRequestBodyInit | null) {
  inFlight += 1;
  this.addEventListener('loadend', () => ended(urls.get(this) ?? ''), { once: true });

  return send.call(this, body);
};

const pageFetch = window.fetch;

window.fetch = async (...args: Parameters<typeof fetch>): Promise<Response> => {
  inFlight += 1;

  const url = args[0] instanceof Request ? args[0].url : String(args[0]);

  // Counted until the headers: the quiet time of `networkIdle` covers the body
  try {
    return await pageFetch(...args);
  } finally {
    ended(url);
  }
};

/** Nothing downloading for `quietMs`: the view is loaded, as far as the network tells */
export const networkIdle = (quietMs = 1000): boolean => inFlight === 0 && performance.now() - lastEnd >= quietMs;

/** Some answered request's URL contains `part` */
export const answeredSome = (part: string): boolean => answered.some((url) => url.includes(part));

/** The requests in flight, for the results' details */
export const downloading = (): number => inFlight;
