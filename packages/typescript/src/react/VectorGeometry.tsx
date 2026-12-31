/** `<Geometry>`: the fills, lines and buildings of the vector tiles around drawn as geometry (`VectorTiles.vectors`),
 * among the layers of the components; `<VectorGeometry>`, the same with tiles of its own */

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
import type { VectorLayer } from '../generated/cartography/vectors.ts';
import type { Tiles3dOptions } from '../generated/city/tiles3d.ts';
import type { RoofMode } from '../generated/types.ts';
import type { Json, Style, StyleLayer } from '../style/style.ts';
import type { Drape } from '../types.ts';
import { MapContext, SwipeContext, tellingRefusal, useRank, useStableOptions, VectorTilesContext } from './context.ts';
import { VectorTiles } from './VectorTiles.tsx';

export interface GeometryProps {
  /** The style layers drawn (default all its fills and lines); another function makes the layer anew, so keep it in a
   * memo or at the module's level */
  layers?: (layer: StyleLayer) => boolean;
  /** The line layers that glow at night (default those whose id names a road); another function makes the layer anew,
   * as `layers` */
  streets?: (layer: StyleLayer) => boolean;
  /** Style layers of the style's source drawn after them (as `vectors({ extraLayers })`: a `fill-extrusion` raising
   * buildings the style draws flat); compared by value, others make the layer anew */
  extraLayers?: StyleLayer[];
  /** The buildings' roofs (as `vectors({ roofs })`: `'data'` by default); another one makes the layer anew */
  roofs?: RoofMode;
  /** 3D buildings in place of the style's raised ones where they have some (as `vectors({ buildings3d })`:
   * `batiments3d()`); compared by value, another one makes the layer anew */
  buildings3d?: Tiles3dOptions;
  /** The buildings' walls show their windows (default false: `setFacades`, the tiles not cut again) */
  facades?: boolean;
  /** A raster layer draped on the buildings' roofs (`setDrape`, the tiles not cut again); keep the same object from one
   * render to the next (`useMemo`) */
  drape?: Drape | undefined;
  /** Paint properties over the style's (`setPaintProperty`), by style layer id, or by style layer drawn once the style
   * is loaded (a function of the style layer): compared by value, only those changed sent; one taken out
   * keeps its last value */
  paint?: Paint | ((layer: StyleLayer) => Record<string, Json> | undefined);
  /** Shown (default true) */
  visible?: boolean;
  /** Its place among the layers of the components (as `<Layer order>`) */
  order?: number;
  /** The layer, once created and each time it is made anew */
  onLayer?: (layer: VectorLayer) => void;
  ref?: Ref<VectorLayer | undefined>;
}

export interface VectorGeometryProps extends GeometryProps {
  /** A style URL or object (default OpenFreeMap's Positron); another one makes the layer anew */
  style?: string | Style;
}

/** Paint properties by style layer id */
type Paint = Record<string, Record<string, Json>>;

/** The paint properties of `next` that differ from those of `sent`, as `[layer, name, value]` */
const changed = (sent: Paint | undefined, next: Paint | undefined): [layer: string, name: string, value: Json][] =>
  Object.entries(next ?? {}).flatMap(([layer, properties]) =>
    Object.entries(properties)
      .filter(([name, value]) => JSON.stringify(sent?.[layer]?.[name]) !== JSON.stringify(value))
      .map(([name, value]): [string, string, Json] => [layer, name, value]),
  );

const GeometryComponent = forwardRef<VectorLayer | undefined, Omit<GeometryProps, 'ref'>>(function Geometry(
  {
    layers,
    streets,
    extraLayers,
    roofs,
    buildings3d,
    facades = false,
    drape,
    paint,
    visible = true,
    order = 0,
    onLayer,
  },
  ref,
) {
  const binding = useContext(MapContext);
  const tiles = useContext(VectorTilesContext);
  const swipe = useContext(SwipeContext);
  const latest = useRef({ order, onLayer });
  /** The paint properties sent to the current layer */
  const sent = useRef<Paint>(undefined);
  const [layer, setLayer] = useState<VectorLayer>();
  const rank = useRank();
  // The tileset and the extra layers by value: objects written inline keep the layer
  const tileset = useStableOptions({ buildings3d, extraLayers });

  latest.current = { order, onLayer };
  useImperativeHandle(ref, () => layer, [layer]);

  // The geometry layer created once the tiles are there, in the declared order; made anew when the layers kept, the
  // streets or the roofs change; removed when unmounted
  useEffect(() => {
    if (!binding || !tiles) return;

    const created = tiles.vectors({
      ...(layers && { layers }),
      ...(streets && { streets }),
      ...(tileset.extraLayers && { extraLayers: tileset.extraLayers }),
      ...(roofs && { roofs }),
      ...(tileset.buildings3d && { buildings3d: tileset.buildings3d }),
    });

    binding.order.place(created, latest.current.order, { rank });
    swipe?.set(created);
    sent.current = undefined;
    setLayer(created);
    latest.current.onLayer?.(created);

    return () => {
      binding.order.remove(created);
      swipe?.unset(created);
      // Gone already with its tiles, or with the map
      if (binding.map.hasLayer(created)) created.remove();
      setLayer(undefined);
    };
  }, [binding, swipe, tiles, layers, streets, roofs, tileset, rank]);

  // The paint properties changed since the last ones sent (all of them to a layer made anew), those of a function
  // once the style is loaded; a later render or layer drops the wait
  useEffect(() => {
    if (!binding || !layer) return;

    const apply = (next: Paint | undefined) => {
      changed(sent.current, next).forEach(([id, name, value]) => {
        tellingRefusal(binding.map, { layer }, () => layer.setPaintProperty(id, name, value));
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
            layer.getStyle().layers.flatMap((l) => {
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
  }, [binding, layer, paint]);

  // The walls' windows shown or not
  useEffect(() => {
    layer?.setFacades(facades);
  }, [layer, facades]);

  // The raster draped on the buildings, or none
  useEffect(() => {
    layer?.setDrape(drape);
  }, [layer, drape]);

  // Shown or hidden
  useEffect(() => {
    layer?.setVisible(visible);
  }, [layer, visible]);

  // A new `order`: moved to its new place among the layers of the components
  useEffect(() => {
    if (binding && layer) binding.order.place(layer, order, { old: layer });
  }, [binding, layer, order]);

  return null;
});

/**
 * The fills, lines and buildings of the vector tiles around (`<VectorTiles>`) drawn as geometry on the globe and the
 * relief (`VectorTiles.vectors`): sharp at any zoom and pitch, restyled by `paint` without cutting the tiles again,
 * picked by feature (`map.pickFeature`). The ref and `onLayer` give its handle (`VectorLayer`: `getStyle`, `featureAt`,
 * `ready`)
 */
export const Geometry = GeometryComponent as (props: GeometryProps) => ReactNode;

const VectorGeometryComponent = forwardRef<VectorLayer | undefined, Omit<VectorGeometryProps, 'ref'>>(
  function VectorGeometry({ style, ...props }, ref) {
    return (
      <VectorTiles {...(style === undefined ? {} : { style })}>
        <GeometryComponent ref={ref} {...props} />
      </VectorTiles>
    );
  },
);

/**
 * The fills and lines of a MapLibre style drawn as geometry, with tiles of its own: a `<Geometry>` in a
 * `<VectorTiles>` of its `style`. Beside its trees, labels or lamps, a `<VectorTiles>` with each of them as children
 * shares one set of tiles
 */
export const VectorGeometry = VectorGeometryComponent as (props: VectorGeometryProps) => ReactNode;
