/** What a map could not load, told by its `error` event, or by the console when nobody listens (as MapLibre) */

import type { Layer } from '../layers/layers.ts';
import type { MapEvents } from '../types.ts';
import { errorWithoutSecrets, withoutSecrets } from '../util/secrets.ts';
import type { MapListeners } from './events.ts';

/** What failed: a layer on the map, one of the description left out (`id`), the relief; the URL asked */
export interface FailedSource {
  layer?: Layer | undefined;
  id?: string | undefined;
  source?: 'terrain' | undefined;
  url?: string | undefined;
}

/** How the console says a failure nobody listens to */
export type SayFailure = (error: Error) => void;

type ErrorEvent = MapEvents['error'];

/** A failure as the `error` event tells it, the secrets of its URLs left out */
export const errorEvent = (error: unknown, { layer, id, source, url }: FailedSource = {}): ErrorEvent => {
  const shown = errorWithoutSecrets(error);

  return { error: shown, message: shown.message, layer, id, source, url: url ? withoutSecrets(url) : undefined };
};

/** Milliseconds the failures met while the map was created wait for a listener: nobody has the map before `create`
 * resolves, and React listens after its next render */
const WAIT_FOR_A_LISTENER_MS = 1000;

/** The failures of a map */
export class MapFailures {
  /** Those met while the map is created; undefined once told, each then told at once */
  #waiting: { event: ErrorEvent; say: SayFailure }[] | undefined = [];
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly listeners: MapListeners) {}

  /** Tells a failure, the secrets of its URLs left out; `say`: how the console says it without a listener */
  tell(error: unknown, what: FailedSource, say: SayFailure = (e) => console.error(e)): void {
    const event = errorEvent(error, what);

    if (this.#waiting) this.#waiting.push({ event, say });
    else this.deliver(event, say);
  }

  /** The map is created: what failed meanwhile goes to the first listener, or soon to the console */
  created(): void {
    if (this.#waiting?.length) this.#timer = setTimeout(() => this.tellWaiting(), WAIT_FOR_A_LISTENER_MS);
    else this.#waiting = undefined;
  }

  /** The page listens to `error`: what waited is told, once the call that listens is over */
  listened(): void {
    if (this.#timer !== undefined) queueMicrotask(() => this.tellWaiting());
  }

  /** The map is destroyed */
  stop(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#waiting = undefined;
  }

  private tellWaiting(): void {
    const waiting = this.#waiting ?? [];

    this.stop();
    waiting.forEach(({ event, say }) => {
      this.deliver(event, say);
    });
  }

  private deliver(event: ErrorEvent, say: SayFailure): void {
    if (this.listeners.has('error')) this.listeners.emit('error', event);
    else say(event.error);
  }
}
