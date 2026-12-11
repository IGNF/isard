/** `<VectorTiles>`: the vector tiles of a MapLibre style, the parts drawn from them as its children (`<Geometry>`,
 * `<Trees>`, `<Lamps>`, `<Furniture>`, `<Labels>`) sharing its tiles and its workers */

import {
  type ForwardedRef,
  forwardRef,
  type ReactNode,
  type Ref,
  useContext,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import type { RasterLayer } from '../cartography/raster.api.ts';
import type { SymbolLayer } from '../cartography/symbols.ts';
import type { VectorExtrusionOptions } from '../cartography/vectortiles/extrusions.ts';
import type { FurnitureOptions } from '../cartography/vectortiles/furniture.ts';
import type { LabelsOptions } from '../cartography/vectortiles/labels.ts';
import type { LampsOptions } from '../cartography/vectortiles/lamps.ts';
import type { StreetWindLayer, StreetWindOptions } from '../cartography/vectortiles/street-wind.ts';
import type { TreesOptions } from '../cartography/vectortiles/trees.ts';
import type {
  VectorRasterOptions,
  VectorTiles as VectorTilesHandle,
  VectorTilesOptions,
} from '../cartography/vectortiles.ts';
import type { ExtrusionLayer } from '../city/extrusions.ts';
import type { ModelLayer } from '../city/models.api.ts';
import type { LabelCandidate } from '../decoding/basemap/protocol.ts';
import type { Layer as LayerHandle } from '../layers/layers.ts';
import { MapContext, useStableOptions, VectorTilesContext } from './context.ts';

export interface VectorTilesProps extends VectorTilesOptions {
  /** The vector tiles, once made and each time they are made anew (another style, other workers) */
  onTiles?: (tiles: VectorTilesHandle) => void;
  ref?: Ref<VectorTilesHandle | undefined>;
  /** The parts drawn from its tiles: `<Geometry>`, `<Trees>`, `<Lamps>`, `<Furniture>`, `<Labels>`, or a component of
   * your own using `useVectorTiles` */
  children?: ReactNode;
}

const VectorTilesComponent = forwardRef<VectorTilesHandle | undefined, Omit<VectorTilesProps, 'ref'>>(
  function VectorTiles({ children, onTiles, ...options }, ref) {
    const binding = useContext(MapContext);
    const stable = useStableOptions(options);
    const latest = useRef(onTiles);
    const [tiles, setTiles] = useState<VectorTilesHandle>();

    latest.current = onTiles;
    useImperativeHandle(ref, () => tiles, [tiles]);

    // Made once the map is there, anew when its options change; destroyed with its parts when unmounted
    useEffect(() => {
      if (!binding) return;

      const made = binding.map.vectorTiles(stable);

      setTiles(made);
      latest.current?.(made);

      return () => {
        made.remove();
        setTiles(undefined);
      };
    }, [binding, stable]);

    return <VectorTilesContext.Provider value={tiles}>{children}</VectorTilesContext.Provider>;
  },
);

/**
 * The vector tiles of a MapLibre style (`map.vectorTiles`), its children drawing from them: the style's fills, lines
 * and buildings as geometry (`<Geometry>`), its trees, street lamps, street furniture, labels. One set of tiles and
 * workers for all of them: the tiles fetched and decoded once. Its options (`style`, `workers`…) compared by value: an
 * inline object keeps the tiles, another style makes them anew. The ref and `onTiles` give its handle
 * (`VectorTiles`).
 *
 * ```tsx
 * <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
 *   <Geometry roofs="generated" />
 *   <Trees />
 *   <Labels />
 * </VectorTiles>
 * ```
 */
export const VectorTiles = VectorTilesComponent as (props: VectorTilesProps) => ReactNode;

/** The vector tiles of the `<VectorTiles>` around, once made (undefined before): a part of your own drawn from them
 * (`streetWind`, `raster`…) */
export const useVectorTiles = (): VectorTilesHandle | undefined => useContext(VectorTilesContext);

/** What a part drawn from the vector tiles around takes besides its options */
interface PartHandle<L> {
  /** The layer, once made and each time it is made anew */
  onLayer?: (layer: L) => void;
}

/** The props of a part: its options (those of its `VectorTiles` method), its handle */
type PartProps<O, L> = O & PartHandle<L> & { ref?: Ref<L | undefined> };

/** A part drawn from the vector tiles around: made by `make` once they are there, anew when its options change
 * (compared by value, `useStableOptions`), removed when unmounted; its layer */
const usePart = <O extends object, L extends LayerHandle>(
  make: (tiles: VectorTilesHandle, options: O) => L,
  props: O & PartHandle<L>,
  ref: ForwardedRef<L | undefined>,
): L | undefined => {
  const binding = useContext(MapContext);
  const tiles = useContext(VectorTilesContext);
  // Its options: its props but `onLayer` (a function written inline would make it anew at each render)
  const stable = useStableOptions({ ...props, onLayer: undefined });
  const latest = useRef(props.onLayer);
  const [layer, setLayer] = useState<L>();

  latest.current = props.onLayer;
  useImperativeHandle(ref, () => layer, [layer]);
  useEffect(() => {
    if (!binding || !tiles) return;

    const made = make(tiles, stable);

    setLayer(made);
    latest.current?.(made);

    return () => {
      // Gone already with its tiles, or with the map
      if (binding.map.hasLayer(made)) made.remove();
      setLayer(undefined);
    };
  }, [binding, tiles, stable, make]);

  return layer;
};

/** The parts' layers made from the vector tiles (at the module's level: the same functions from render to render) */
const makeTrees = (tiles: VectorTilesHandle, options: TreesOptions) => tiles.trees(options);
const makeLamps = (tiles: VectorTilesHandle, options: LampsOptions) => tiles.lamps(options);
const makeFurniture = (tiles: VectorTilesHandle, options: FurnitureOptions) => tiles.furniture(options);
const makeLabels = (tiles: VectorTilesHandle, options: LabelsOptions) => tiles.labels(options);
const makeRaster = (tiles: VectorTilesHandle, options: VectorRasterOptions) => tiles.raster(options);
const makeExtrusions = (tiles: VectorTilesHandle, options: VectorExtrusionOptions<Record<string, unknown>>) =>
  tiles.extrusions(options);
const makeStreetWind = (tiles: VectorTilesHandle, options: StreetWindOptions) => tiles.streetWind(options);

const TreesComponent = forwardRef<ModelLayer | undefined, TreesOptions & PartHandle<ModelLayer>>(
  function Trees(props, ref) {
    usePart(makeTrees, props, ref);

    return null;
  },
);

const LampsComponent = forwardRef<ModelLayer | undefined, LampsOptions & PartHandle<ModelLayer>>(
  function Lamps(props, ref) {
    usePart(makeLamps, props, ref);

    return null;
  },
);

const FurnitureComponent = forwardRef<ModelLayer | undefined, FurnitureOptions & PartHandle<ModelLayer>>(
  function Furniture(props, ref) {
    usePart(makeFurniture, props, ref);

    return null;
  },
);

const LabelsComponent = forwardRef<
  SymbolLayer<LabelCandidate> | undefined,
  LabelsOptions & PartHandle<SymbolLayer<LabelCandidate>>
>(function Labels(props, ref) {
  usePart(makeLabels, props, ref);

  return null;
});

const ExtrusionsComponent = forwardRef<
  ExtrusionLayer<Record<string, unknown>> | undefined,
  VectorExtrusionOptions<Record<string, unknown>> & PartHandle<ExtrusionLayer<Record<string, unknown>>>
>(function Extrusions(props, ref) {
  usePart(makeExtrusions, props, ref);

  return null;
});

const RasterComponent = forwardRef<RasterLayer | undefined, VectorRasterOptions & PartHandle<RasterLayer>>(
  function Raster(props, ref) {
    usePart(makeRaster, props, ref);

    return null;
  },
);

const StreetWindComponent = forwardRef<
  StreetWindLayer | undefined,
  StreetWindOptions & { wind?: [u: number, v: number] } & PartHandle<StreetWindLayer>
>(function StreetWind({ wind, ...props }, ref) {
  const layer = usePart(makeStreetWind, props, ref);
  const [u, v] = wind ?? [Number.NaN, Number.NaN];

  // The wind given: the flow round the buildings turned to it, not computed again
  useEffect(() => {
    if (layer && Number.isFinite(u) && Number.isFinite(v)) layer.setWind([u, v]);
  }, [layer, u, v]);

  return null;
});

/** The trees of the vector tiles around on their woods, forests and grass, as 3D models (`VectorTiles.trees`: its
 * options as props) */
export const Trees = TreesComponent as (props: PartProps<TreesOptions, ModelLayer>) => ReactNode;

/** Street lamps along the streets of the vector tiles around, lit at night (`VectorTiles.lamps`) */
export const Lamps = LampsComponent as (props: PartProps<LampsOptions, ModelLayer>) => ReactNode;

/** The street furniture of the vector tiles around: bus shelters, waste baskets, post boxes, fountains, bicycle racks,
 * benches (`VectorTiles.furniture`) */
export const Furniture = FurnitureComponent as (props: PartProps<FurnitureOptions, ModelLayer>) => ReactNode;

/** The labels of the vector tiles around (`VectorTiles.labels`): hidden by the buildings of a `<Geometry>` beside
 * them */
export const Labels = LabelsComponent as (props: PartProps<LabelsOptions, SymbolLayer<LabelCandidate>>) => ReactNode;

/** The buildings of the vector tiles around as an extrusion layer, its style per feature (`VectorTiles.extrusions`:
 * its options as props; functions compared by identity, so at the module's level or in a memo). The properties of
 * its features named by `<Extrusions<Building> …>` */
export const Extrusions = ExtrusionsComponent as <P = Record<string, unknown>>(
  props: PartProps<VectorExtrusionOptions<P>, ExtrusionLayer<P>>,
) => ReactNode;

/** The wind in the streets of the vector tiles around, round their buildings (`VectorTiles.streetWind`: its options as
 * props); `wind` the wind above the town, `[u, v]` m/s, the flow turned to it as it changes */
export const StreetWind = StreetWindComponent as (
  props: PartProps<StreetWindOptions & { wind?: [u: number, v: number] }, StreetWindLayer>,
) => ReactNode;

/** The fills, lines and circles of the vector tiles around drawn into images over the ground (`VectorTiles.raster`): the
 * light way over the relief, under 3D buildings (their own drawn as geometry by a `<Geometry>`, or none) */
export const Raster = RasterComponent as (props: PartProps<VectorRasterOptions, RasterLayer>) => ReactNode;
