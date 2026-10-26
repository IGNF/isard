/** `<VectorGeometry>`: the fills and lines of a MapLibre style drawn as geometry (`vectorTiles().vectors()`), among the
 * layers of the components */

import {
  forwardRef,
  type ReactNode,
  type Ref,
  useContext,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import type { Style, StyleLayer } from '../basemap/vectorstyle.ts';
import type { VectorLayer, VectorSublayer } from '../layers/vectors.ts';
import type { RoofMode } from '../workers/basemap/geometry.ts';
import { MapContext, SwipeContext } from './context.ts';

export interface VectorGeometryProps {
  /** A style URL or object (default OpenFreeMap's Positron); another one makes the layer anew */
  style?: string | Style;
  /** The style layers drawn (default all its fills and lines); another function makes the layer anew, so keep it in a
   * memo or at the module's level */
  layers?: (layer: StyleLayer) => boolean;
  /** The line layers that glow at night (default those whose id names a road); another function makes the layer anew,
   * as `layers` */
  streets?: (layer: StyleLayer) => boolean;
  /** The buildings' roofs (as `vectors({ roofs })`: `'data'` by default); another one makes the layer anew */
  roofs?: RoofMode;
  /** The buildings' walls show their windows (default false: `setFacades`, the tiles not cut again) */
  facades?: boolean;
  /** Paint properties over the style's (`setPaintProperty`), by style layer id, or by style layer drawn once the style
   * is loaded (a function of its id, kind, source layer): compared by value, only those changed sent; one taken out
   * keeps its last value */
  paint?: Paint | ((layer: VectorSublayer) => Record<string, unknown> | undefined);
  /** Shown (default true) */
  visible?: boolean;
  /** Its place among the layers of the components (as `<Layer order>`) */
  order?: number;
  /** The layer, once created and each time it is made anew */
  onLayer?: (layer: VectorLayer) => void;
  ref?: Ref<VectorLayer | undefined>;
}

/** Paint properties by style layer id */
type Paint = Record<string, Record<string, unknown>>;

/** The paint properties of `next` that differ from those of `sent`, as `[layer, name, value]` */
const changed = (sent: Paint | undefined, next: Paint | undefined): [layer: string, name: string, value: unknown][] =>
  Object.entries(next ?? {}).flatMap(([layer, properties]) =>
    Object.entries(properties)
      .filter(([name, value]) => JSON.stringify(sent?.[layer]?.[name]) !== JSON.stringify(value))
      .map(([name, value]): [string, string, unknown] => [layer, name, value]),
  );

const VectorGeometryComponent = forwardRef<VectorLayer | undefined, Omit<VectorGeometryProps, 'ref'>>(
  function VectorGeometry(
    { style, layers, streets, roofs, facades = false, paint, visible = true, order = 0, onLayer },
    ref,
  ) {
    const binding = useContext(MapContext);
    const swipe = useContext(SwipeContext);
    const latest = useRef({ order, onLayer });
    /** The paint properties sent to the current layer */
    const sent = useRef<Paint>(undefined);
    const [layer, setLayer] = useState<VectorLayer>();

    latest.current = { order, onLayer };
    useImperativeHandle(ref, () => layer, [layer]);

    // The tiles and their geometry layer created once the map is there, in the declared order; made anew when the
    // style, the layers kept, the streets or the roofs change; the tiles (and their layer) destroyed when unmounted
    useEffect(() => {
      if (!binding) return;

      const tiles = binding.map.vectorTiles(style === undefined ? {} : { style });
      const created = tiles.vectors({
        ...(layers && { layers }),
        ...(streets && { streets }),
        ...(roofs && { roofs }),
      });

      binding.order.place(created, latest.current.order);
      swipe?.set(created);
      sent.current = undefined;
      setLayer(created);
      latest.current.onLayer?.(created);

      return () => {
        binding.order.remove(created);
        swipe?.unset(created);
        tiles.destroy();
        setLayer(undefined);
      };
    }, [binding, swipe, style, layers, streets, roofs]);

    // The paint properties changed since the last ones sent (all of them to a layer made anew), those of a function
    // once the style is loaded; a later render or layer drops the wait
    useEffect(() => {
      if (!layer) return;

      const apply = (next: Paint | undefined) => {
        changed(sent.current, next).forEach(([id, name, value]) => {
          layer.setPaintProperty(id, name, value);
        });
        sent.current = next;
      };

      if (typeof paint !== 'function') {
        apply(paint);

        return;
      }

      const wait = { live: true };

      layer.ready.then(
        () => {
          if (!wait.live) return;
          apply(
            Object.fromEntries(
              layer.layers.flatMap((l) => {
                const properties = paint(l);

                return properties ? [[l.id, properties]] : [];
              }),
            ),
          );
        },
        () => undefined,
      );

      return () => {
        wait.live = false;
      };
    }, [layer, paint]);

    // The walls' windows shown or not
    useEffect(() => {
      layer?.setFacades(facades);
    }, [layer, facades]);

    // Shown or hidden
    useEffect(() => {
      layer?.setVisible(visible);
    }, [layer, visible]);

    // A new `order`: moved to its new place among the layers of the components
    useEffect(() => {
      if (binding && layer) binding.order.place(layer, order, layer);
    }, [binding, layer, order]);

    return null;
  },
);

/**
 * The fills and lines of a MapLibre style drawn as geometry on the globe and the relief (`vectorTiles().vectors()`):
 * sharp at any zoom and pitch, restyled by `paint` without cutting the tiles again, picked by feature
 * (`map.pickFeature`). The ref and `onLayer` give its handle (`VectorLayer`: `layers`, `featureAt`, `ready`)
 */
export const VectorGeometry = VectorGeometryComponent as (props: VectorGeometryProps) => ReactNode;
