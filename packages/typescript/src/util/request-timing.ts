/**
 * The requests of a page and of its workers while a report records (`GeoMap.report`): each context observes its own
 * resource timings, the workers posting theirs on a channel the page listens to. Nothing is observed otherwise.
 */

/** The channel of this page and its workers: a name of its own, every page of the site hearing a channel's messages.
 * The workers have it with their first message (`modules`) */
export const REQUEST_CHANNEL = `isard-requests-${Math.random().toString(36).slice(2)}`;

/** A request done: its URL, duration (ms), bytes over the network and status (0 where the server hides them: no
 * `Timing-Allow-Origin`) */
export interface TimedRequest {
  url: string;
  ms: number;
  bytes: number;
  status: number;
}

type ChannelMessage = { record: boolean } | { requests: TimedRequest[] };

const timed = (entry: PerformanceEntry): TimedRequest | undefined => {
  if (!(entry instanceof PerformanceResourceTiming)) return undefined;

  // Given up before its end: the browser gives it an end of 0, and a negative duration
  if (entry.duration < 0) return undefined;

  // `responseStatus`: not in every browser yet
  const status: unknown = Reflect.get(entry, 'responseStatus');

  return {
    url: entry.name,
    ms: entry.duration,
    bytes: entry.transferSize,
    status: typeof status === 'number' ? status : 0,
  };
};

/** Observes the resource timings of this context, each batch to `add`; the observer's end */
const observe = (add: (requests: TimedRequest[]) => void): (() => void) => {
  if (typeof PerformanceObserver === 'undefined') return () => {};

  const observer = new PerformanceObserver((list) => {
    add(list.getEntries().flatMap((entry) => timed(entry) ?? []));
  });

  observer.observe({ type: 'resource' });

  return () => observer.disconnect();
};

/** In a worker: posts its requests on its page's channel (`name`: `REQUEST_CHANNEL`) while a page's report records */
export const postRequestTimings = (name: string): void => {
  if (typeof BroadcastChannel === 'undefined') return;

  const channel = new BroadcastChannel(name);
  let stop: (() => void) | undefined;

  channel.onmessage = ({ data }: MessageEvent<ChannelMessage>) => {
    if (!('record' in data)) return;
    stop?.();
    stop = data.record ? observe((requests) => channel.postMessage({ requests })) : undefined;
  };
};

/** In the page: records its requests and its workers' until the end returned, which gives them */
export const recordRequests = (): (() => TimedRequest[]) => {
  const requests: TimedRequest[] = [];
  const add = (more: TimedRequest[]) => {
    requests.push(...more);
  };
  const stop = observe(add);
  const channel = typeof BroadcastChannel === 'undefined' ? undefined : new BroadcastChannel(REQUEST_CHANNEL);

  if (channel) {
    channel.onmessage = ({ data }: MessageEvent<ChannelMessage>) => {
      if ('requests' in data) add(data.requests);
    };
    channel.postMessage({ record: true });
  }

  return () => {
    stop();
    channel?.postMessage({ record: false });
    channel?.close();

    return requests;
  };
};
