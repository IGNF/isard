/**
 * The map of the notebook's widget, driven by messages: it makes the map from the options the app (the Python side)
 * sends, keeps its layers as the app's (added, their data set again, built again, removed, in the app's order),
 * answers the app's calls and tells it of the clicks and of where the camera stops. Bundled into the widget's script
 * (`widget.ts`, `scripts/build-widget.ts`).
 */
import { GeoMap } from 'isard';
import { evaluate, Invoker } from './invoke.ts';
import { Layers } from './layers.ts';
import type { MapCamera, MapClick, MapLayer, ToApp, ToPage } from './protocol.ts';

/** How the page talks to the app: the notebook widget's traits and messages (`widget.ts`) */
export interface Transport {
  send(message: ToApp): void;
  listen(on: (message: ToPage) => void): void;
}

const isRecordOf = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const cameraOf = (map: GeoMap): MapCamera => {
  const { center, zoom, pitch, bearing } = map.getCamera();

  return { center, zoom, pitch, bearing };
};

/** Makes the map in `container` once the app sends its options, then follows the app; what it returns destroys the
 * map (a notebook's widget taken away) */
export const start = (link: Transport, container: HTMLElement): (() => void) => {
  /** This view of the map among those the app shows (a cell run again, the map shown twice), so that the calls made
   * before it are replayed to it alone */
  const view = Math.random().toString(36).slice(2);
  const state: {
    map?: GeoMap;
    layers?: Layers;
    invoker?: Invoker;
    /** The app's layers, the last it sent */
    wanted?: MapLayer[];
    /** Whether the calls made before this view were run */
    replayed?: boolean;
    gone?: boolean;
  } = {};
  const fail = (error: unknown) => link.send({ kind: 'error', message: String(error) });

  const handle = (message: ToPage) => {
    const { layers, invoker } = state;

    if (message.kind === 'init') {
      if (state.map) return;
      state.wanted = message.layers;
      void create(message.options).catch(fail);

      return;
    }
    if (message.kind === 'layers') {
      // Before the map: the last ones kept for it
      state.wanted = message.layers;
      layers?.set(message.layers);

      return;
    }
    if (message.kind === 'replay') {
      if (message.view !== view || state.replayed) return;
      state.replayed = true;
      message.messages.forEach(handle);

      return;
    }
    // A call sent before the replay is in it, after those it may need
    if (!invoker || !state.replayed) return;

    // A call is an invoke of the map's method, its references (a date, a handle) resolved the same way
    const invoke =
      message.kind === 'call'
        ? { ...message, target: 'map', answer: false }
        : { ...message, answer: message.answer ?? false };
    const { id } = invoke;

    invoker.run(invoke).then(
      (value) => link.send({ kind: 'result', id, value: value ?? null }),
      (error: unknown) => link.send({ kind: 'failed', id, message: String(error) }),
    );
  };

  const create = async (options: Record<string, unknown>) => {
    // The options' references (a date, an export of isard) made their values first
    const resolved = await new Invoker({}, () => undefined).resolve(options);
    const map = await GeoMap.create(container, isRecordOf(resolved) ? resolved : options);

    // Taken away while it was being made
    if (state.gone) {
      map.destroy();

      return;
    }

    const layers = new Layers({
      map,
      evaluate: (code) => evaluate(code, map),
      onRefused: (id, error) => link.send({ kind: 'error', message: `layer ${id}: ${String(error)}` }),
    });

    state.map = map;
    state.layers = layers;
    state.invoker = new Invoker(map, (callback, args) => link.send({ kind: 'event', callback, args }));
    map.on('click', async ({ point, lonLat }) => {
      const hit = await map.pickFeature(point, { layers: layers.all });
      const layer = hit && layers.idOf(hit.layer);
      const click: MapClick = {
        point,
        lonLat,
        feature: layer ? { layer, properties: hit.feature?.properties ?? {} } : undefined,
      };

      link.send({ kind: 'click', click });
    });
    map.on('moveend', () => link.send({ kind: 'moveend', camera: cameraOf(map) }));
    // The GPU device lost, the map made again lighter or left blank
    map.on('gpulost', ({ reason, message, losses, restored }) =>
      link.send({
        kind: 'error',
        message: `the GPU device was lost (${reason}: ${message}; ${losses} so far), ${restored ? 'the map made again, lighter' : 'no new device: the map left blank'}`,
      }),
    );
    layers.set(state.wanted ?? []);
    link.send({ kind: 'ready', view });
  };

  link.listen(handle);
  link.send({ kind: 'loaded' });

  return () => {
    state.gone = true;
    state.map?.destroy();
  };
};
