/** The listeners of the map's events, and of its markers' and popups': added, called, cleared with their object. */

import type { MapEvents } from '../types.ts';
import { report } from '../util/report.ts';

/** The listeners of an object's events (`E`, the map's by default), by type */
export class MapListeners<E = MapEvents> {
  /** An event's listeners, there once it has had one; each takes its own type's event (`on`, `emit`) */
  private readonly listeners = new Map<keyof E, Set<(event: never) => void>>();

  /** Listens to an event; returns the function that stops listening */
  on<K extends keyof E>(type: K, listener: (event: E[K]) => void): () => void {
    const listeners = this.listeners.get(type) ?? new Set();

    listeners.add(listener);
    this.listeners.set(type, listeners);

    return () => listeners.delete(listener);
  }

  /** Calls the listeners; one that throws is reported and does not stop the others nor the frame */
  emit<K extends keyof E>(type: K, event: E[K]): void {
    this.listeners.get(type)?.forEach((listener) => {
      try {
        listener(event as never);
      } catch (error) {
        report(error);
      }
    });
  }

  /** Something listens to `type` */
  has(type: keyof E): boolean {
    return (this.listeners.get(type)?.size ?? 0) > 0;
  }

  /** Forgets every listener, an event being told stopping there */
  clear(): void {
    this.listeners.forEach((listeners) => {
      listeners.clear();
    });
  }
}
