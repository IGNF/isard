/** The map's layers kept as the app's (`Layers`), a layer the map refuses told and left out, the others not held back */
import type { FeatureData, GeoMap, Layer, LayerSpec } from 'isard';
import { layerSpec, type MapLayer, planLayers, withProperties } from './protocol.ts';

/** A layer's data, given anew */
const withData = (layer: Layer): ((data: FeatureData) => void) | undefined => {
  const set: unknown = Reflect.get(layer, 'setData');

  return typeof set === 'function' ? (data) => Reflect.apply(set, layer, [data]) : undefined;
};

/** A value per feature colored by the layer's `ramp` (`values`, numbers, null for none), set on a layer that takes
 * them (`setValues`); without them, the layer goes back to its own color */
const setValues = (layer: Layer, values: unknown): void => {
  const set: unknown = Reflect.get(layer, 'setValues');

  if (typeof set !== 'function') return;

  const numbers = Array.isArray(values)
    ? Float32Array.from(values, (v) => (typeof v === 'number' ? v : Number.NaN))
    : undefined;

  Reflect.apply(set, layer, [numbers]);
};

/** Whether a value is an object with a `type`, as the data of a GeoJSON the app wrote; the SDK's `isFeatureData`
 * (`util/geojson.ts`) checks more, for a downloaded file */
const hasType = (value: unknown): value is FeatureData =>
  typeof value === 'object' && value !== null && 'type' in value;

/** What the layers need: the map they are added to, the value of an option's own code, where a refusal is told */
interface LayersOptions {
  map: Pick<GeoMap, 'add'>;
  evaluate: (code: string) => unknown;
  onRefused: (id: string, error: unknown) => void;
}

/** The map's layers, as the app's: by id, each with its options as JSON */
export class Layers {
  /** A layer the map refused is held without a `layer`: tried again once its options change, not at each change of
   * another. `valued`: it was given `values` */
  private readonly held = new Map<string, { layer?: Layer; json: string; valued?: boolean }>();

  constructor(private readonly options: LayersOptions) {}

  /** Brings the map's layers to the app's: added, their data set again, built again, removed, then put in order */
  set(layers: readonly MapLayer[]): void {
    const plan = planLayers(new Map([...this.held].map(([id, { json }]) => [id, json])), layers);

    plan.remove.forEach((id) => {
      this.take(id);
    });
    plan.data.forEach((wanted) => {
      const { layer, valued } = this.held.get(wanted.id) ?? {};
      const setData = layer && withData(layer);

      if (layer && setData && hasType(wanted.data)) {
        const { data, values } = wanted;

        this.attempt(wanted, () => {
          setData(data);
          // Also to take away those it had
          if (values !== undefined || valued) setValues(layer, values);

          return layer;
        });
      } else {
        plan.rebuild.push(wanted);
      }
    });
    plan.rebuild.forEach(({ id }) => {
      this.take(id);
    });
    [...plan.add, ...plan.rebuild].forEach((wanted) => {
      this.attempt(wanted, () => this.make(wanted));
    });
    // The app's order, the last on top (an id given twice at its last place). From the top down: each layer goes under
    // one already in its place
    const ids = new Set(layers.map(({ id }) => id).reverse());
    const topDown = [...ids].flatMap((id) => this.held.get(id)?.layer ?? []);

    topDown.slice(1).forEach((layer, i) => {
      layer.moveBefore(topDown[i]);
    });
  }

  /** The app's id of a layer of the map */
  idOf(layer: Layer): string | undefined {
    return [...this.held].find(([, held]) => held.layer === layer)?.[0];
  }

  get all(): Layer[] {
    return [...this.held.values()].flatMap(({ layer }) => layer ?? []);
  }

  private take(id: string): void {
    this.held.get(id)?.layer?.remove();
    this.held.delete(id);
  }

  /** Holds the layer `make` gives for `wanted`, or none when it throws: told, the other layers go on */
  private attempt(wanted: MapLayer, make: () => Layer): void {
    const json = JSON.stringify(layerSpec(wanted));

    try {
      this.held.set(wanted.id, { layer: make(), json, valued: wanted.values !== undefined });
    } catch (error) {
      this.take(wanted.id);
      this.held.set(wanted.id, { json });
      this.options.onRefused(wanted.id, error);
    }
  }

  private make(wanted: MapLayer): Layer {
    const { values, ...spec } = layerSpec(wanted);
    const layer = this.options.map.add(
      withProperties({ ...spec, type: wanted.type }, this.options.evaluate) as LayerSpec,
    );

    if (values !== undefined) setValues(layer, values);

    return layer;
  }
}
