/**
 * The map of the notebook's widget, driven by messages: it makes the map from the options the app (the Python side)
 * sends, keeps its layers as the app's (added, their data set again, built again, removed, in the app's order),
 * answers the app's calls and tells it of the clicks and of where the camera stops. Bundled into the widget's script
 * (`widget.ts`, `scripts/build-widget.ts`).
 */
import { type FeatureData, GeoMap, type Layer, type LayerSpec } from 'isard';
import { evaluate, Invoker } from './invoke.ts';
import {
  type CallName,
  layerSpec,
  type MapCalls,
  type MapCamera,
  type MapClick,
  type MapLayer,
  planLayers,
  type ToApp,
  type ToPage,
  withProperties,
} from './protocol.ts';

/** How the page talks to the app: the notebook widget's traits and messages (`widget.ts`) */
export interface Transport {
  send(message: ToApp): void;
  listen(on: (message: ToPage) => void): void;
}

/** A layer's data, given anew */
const withData = (layer: Layer): ((data: FeatureData) => void) | undefined => {
  const set: unknown = Reflect.get(layer, 'setData');

  return typeof set === 'function' ? (data) => Reflect.apply(set, layer, [data]) : undefined;
};

/** A value per feature colored by the layer's `ramp` (`values`, numbers, null for none), set on a layer that takes
 * them (`setValues`) */
const setValues = (layer: Layer, values: unknown): void => {
  const set: unknown = Reflect.get(layer, 'setValues');

  if (typeof set !== 'function' || !Array.isArray(values)) return;
  Reflect.apply(set, layer, [Float32Array.from(values, (v) => (typeof v === 'number' ? v : Number.NaN))]);
};

/** The map's layers, as the app's: by id, each with its options as JSON */
class Layers {
  private readonly held = new Map<string, { layer: Layer; json: string }>();

  constructor(private readonly map: GeoMap) {}

  /** Brings the map's layers to the app's: added, their data set again, built again, removed, then put in order */
  set(layers: readonly MapLayer[]): void {
    const plan = planLayers(new Map([...this.held].map(([id, { json }]) => [id, json])), layers);

    plan.remove.forEach((id) => {
      this.held.get(id)?.layer.remove();
      this.held.delete(id);
    });
    plan.data.forEach((wanted) => {
      const held = this.held.get(wanted.id);
      const setData = held && withData(held.layer);

      if (held && setData && isFeatureData(wanted.data)) {
        setData(wanted.data);
        setValues(held.layer, wanted.values);
        held.json = JSON.stringify(layerSpec(wanted));
      } else {
        plan.rebuild.push(wanted);
      }
    });
    plan.rebuild.forEach((wanted) => {
      this.held.get(wanted.id)?.layer.remove();
      this.held.delete(wanted.id);
    });
    [...plan.add, ...plan.rebuild].forEach((wanted) => {
      const { values, ...spec } = layerSpec(wanted);
      // The app's options, as `map.add` checks them (a layer it cannot make throws, told to the app)
      const layer = this.map.add(
        withProperties({ ...spec, type: wanted.type }, (code) => evaluate(code, this.map)) as LayerSpec,
      );

      setValues(layer, values);
      this.held.set(wanted.id, { layer, json: JSON.stringify(layerSpec(wanted)) });
    });
    // The app's order, the last on top: each layer under the next one
    const ordered = layers.flatMap(({ id }) => this.held.get(id)?.layer ?? []);

    ordered.slice(0, -1).forEach((layer, i) => {
      layer.moveBefore(ordered[i + 1]);
    });
  }

  /** The app's id of a layer of the map */
  idOf(layer: Layer): string | undefined {
    return [...this.held].find(([, held]) => held.layer === layer)?.[0];
  }

  get all(): Layer[] {
    return [...this.held.values()].map(({ layer }) => layer);
  }
}

const isRecordOf = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isFeatureData = (value: unknown): value is FeatureData =>
  typeof value === 'object' && value !== null && 'type' in value;

const cameraOf = (map: GeoMap): MapCamera => {
  const { center, zoom, pitch, bearing } = map.getCamera();

  return { center, zoom, pitch, bearing };
};

/** The app's calls, by name: what each does on the map and answers */
const calls = (map: GeoMap): { [K in CallName]: (...args: MapCalls[K]) => unknown } => ({
  setCamera: (camera) => map.setCamera(camera),
  easeTo: (camera, duration) => map.easeTo(camera, duration),
  flyTo: (camera, duration) => map.flyTo(camera, duration === undefined ? {} : { duration }),
  getCamera: () => cameraOf(map),
  pickSurface: (point) => map.pickSurface(point),
});

/** Runs a call of the app with its arguments as they came (JSON): a call's own checks tell a wrong one */
const run = (handlers: ReturnType<typeof calls>, method: CallName, args: unknown[]): unknown =>
  Reflect.apply(handlers[method], undefined, args);

/** Makes the map in `container` once the app sends its options, then follows the app; what it returns destroys the
 * map (a notebook's widget taken away) */
export const start = (link: Transport, container: HTMLElement): (() => void) => {
  const state: { map?: GeoMap; layers?: Layers; invoker?: Invoker; waiting: ToPage[]; gone?: boolean } = {
    waiting: [],
  };
  const fail = (error: unknown) => link.send({ kind: 'error', message: String(error) });

  const handle = (message: ToPage) => {
    const { map, layers, invoker } = state;

    if (message.kind === 'init') {
      if (state.map) return;
      void create(message.options, message.layers).catch(fail);

      return;
    }
    // Before the map: kept for it
    if (!map || !layers || !invoker) {
      state.waiting.push(message);

      return;
    }
    if (message.kind === 'layers') {
      try {
        layers.set(message.layers);
      } catch (error) {
        fail(error);
      }

      return;
    }
    if (message.kind === 'invoke') {
      const { id } = message;

      invoker.run(message).then(
        (value) => link.send({ kind: 'result', id, value: message.answer ? (value ?? null) : null }),
        (error: unknown) => link.send({ kind: 'failed', id, message: String(error) }),
      );

      return;
    }
    try {
      link.send({ kind: 'result', id: message.id, value: run(calls(map), message.method, message.args) ?? null });
    } catch (error) {
      link.send({ kind: 'failed', id: message.id, message: String(error) });
    }
  };

  const create = async (options: Record<string, unknown>, initial: MapLayer[]) => {
    // The options' references (a date, an export of isard) made their values first
    const resolved = await new Invoker({}, () => undefined).resolve(options);
    const map = await GeoMap.create(container, isRecordOf(resolved) ? resolved : options);

    // Taken away while it was being made
    if (state.gone) {
      map.destroy();

      return;
    }

    const layers = new Layers(map);

    state.map = map;
    state.layers = layers;
    state.invoker = new Invoker(map, (callback, args) => link.send({ kind: 'event', callback, args }));
    layers.set(initial);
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
    // The GPU device lost, the map made again lighter or left blank: told to the app (`onError`)
    map.on('gpulost', ({ reason, message, losses, restored }) =>
      link.send({
        kind: 'error',
        message: `the GPU device was lost (${reason}: ${message}; ${losses} so far), ${restored ? 'the map made again, lighter' : 'no new device: the map left blank'}`,
      }),
    );
    link.send({ kind: 'ready' });
    state.waiting.splice(0).forEach(handle);
  };

  link.listen(handle);
  link.send({ kind: 'loaded' });

  return () => {
    state.gone = true;
    state.map?.destroy();
  };
};
