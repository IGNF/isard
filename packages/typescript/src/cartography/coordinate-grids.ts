/**
 * The coordinate grids over the map: the MGRS grid (`GeoMap.addMgrsGrid`, #263) and a projected CRS's grid
 * (`GeoMap.addCrsGrid`, Lambert-93's kilometric grid by default). Which lines and labels a view shows is computed by
 * the coordinate grids module (`isard-layers::coordinate_grids`, through `bindings/coordinate-grids`), fetched with the
 * first grid, in one call a view; here only their layers: a line layer and a symbol layer each, their data made again
 * as the camera stops.
 */

import type { Feature } from '../data/features.ts';
import type { SymbolLayer } from '../generated/cartography/symbols.ts';
import type { FillLayer, LineLayer } from '../generated/data/features.ts';
import {
  areaOfUse,
  type CrsLike,
  epsgCode,
  forwardMany,
  getCrs,
  gridNorth,
  inverseMany,
  isBuiltInCrs,
} from '../generated/geodesy/geodesy.ts';
import type { CrsGridLabel, CrsGridOptions, MgrsGridLabel, MgrsGridOptions } from '../generated/types.ts';
import {
  type GridDrawing,
  GridLabelKind,
  initSync,
  mgrsGridLines,
  mgrsGridSpacing,
  mgrsGridZones,
  ProjectedGrid,
} from '../generated/wasm/isard_coordinate_grids.js';
import type { GeoMap } from '../map.ts';
import type { LonLat } from '../types.ts';
import { loadedOnce } from '../util/compile.ts';

/** An MGRS grid on the map */
export interface MgrsGrid {
  readonly lines: LineLayer;
  readonly labels: SymbolLayer<MgrsGridLabel> | undefined;
  /** The step drawn now: metres between lines, 0 for the zones alone */
  readonly spacing: number;
  /** Settled once its first lines are drawn (the coordinate grids module fetched with the first grid) */
  readonly ready: Promise<void>;
  remove(): void;
}

/** @internal What a grid needs of the map */
export type MgrsGridHost = Pick<
  GeoMap,
  'getBounds' | 'metersPerPixel' | 'addLines' | 'addSymbols' | 'on' | 'coordinateGridsUrl'
>;
/** @internal What a CRS's grid needs of the map */
export type CrsGridHost = MgrsGridHost & Pick<GeoMap, 'addFills'>;

/** A CRS grid on the map */
export interface CrsGrid {
  /** Its lines */
  readonly lines: LineLayer;
  readonly labels: SymbolLayer<CrsGridLabel> | undefined;
  /** The step drawn now, in the CRS's units */
  readonly spacing: number;
  /** The box of `extent` in the CRS, `[xmin, ymin, xmax, ymax]`, the lines kept inside it; undefined without an extent */
  readonly area: readonly [xmin: number, ymin: number, xmax: number, ymax: number] | undefined;
  /** That box shaded and its edge, when `footprint` asked for them */
  readonly footprint: { readonly shade: FillLayer; readonly edge: LineLayer } | undefined;
  /** Settled once its first lines are drawn (the coordinate grids module fetched with the first grid); `area` is known
   * from then */
  readonly ready: Promise<void>;
  remove(): void;
}

/** Longitude and latitude pairs as positions, from pair `from` to pair `to` */
const positions = (pairs: Float64Array, from = 0, to = pairs.length / 2): LonLat[] => {
  const out: LonLat[] = new Array(to - from);

  // Loops here: every stop of the map makes these again
  for (let i = from; i < to; i++) out[i - from] = [pairs[2 * i] ?? 0, pairs[2 * i + 1] ?? 0];

  return out;
};

/** A view's lines and labels as features, the module's arrays freed */
const featuresOf = <L>(
  drawn: GridDrawing,
  label: (text: string, kind: number) => L,
): { lines: Feature[]; points: Feature<L>[]; spacing: number } => {
  const points = drawn.points();
  const starts = drawn.starts();
  const at = drawn.labelPoints();
  const texts = drawn.labelTexts().split('\n');
  const kinds = drawn.labelKinds();
  const spacing = drawn.spacing;
  const lines: Feature[] = new Array(starts.length);
  const labels: Feature<L>[] = new Array(kinds.length);

  drawn.free();
  for (let i = 0; i < starts.length; i++) {
    const coordinates = positions(points, starts[i], starts[i + 1] ?? points.length / 2);

    lines[i] = { type: 'Feature', geometry: { type: 'LineString', coordinates }, properties: {} };
  }
  for (let i = 0; i < kinds.length; i++) {
    const coordinates: LonLat = [at[2 * i] ?? 0, at[2 * i + 1] ?? 0];
    const properties = label(texts[i] ?? '', kinds[i] ?? 0);

    labels[i] = { type: 'Feature', geometry: { type: 'Point', coordinates }, properties };
  }

  return { lines, points: labels, spacing };
};

/** The coordinate grids module ready, fetched and compiled once for the page, with the first grid */
const loadGrids = loadedOnce('the coordinate grids module', (module) => initSync({ module }));

/** The view a grid is drawn for: its bounds and its metres a pixel (NaN when the map does not say) */
const viewOf = (map: Pick<GeoMap, 'getBounds' | 'metersPerPixel'>) =>
  [...map.getBounds(), map.metersPerPixel() ?? Number.NaN] as const;

/** Calls `redraw`, for a grid just drawn, when the view is no longer the one drawn: at the end of a move, at another
 * size, and once the map has loaded (the relief come under a still camera may move the ground its center shows, so the
 * grid's step). What it returns stops it */
const followView = (map: Pick<MgrsGridHost, 'getBounds' | 'metersPerPixel' | 'on'>, redraw: () => void) => {
  const drawn = { view: viewOf(map) };
  const look = () => {
    const view = viewOf(map);

    if (view.every((value, i) => Object.is(value, drawn.view[i]))) return;
    drawn.view = view;
    redraw();
  };
  const offs = [map.on('moveend', look), map.on('resize', look), map.on('idle', look)];

  return () => {
    offs.forEach((off) => {
      off();
    });
  };
};

/** @internal Adds the MGRS grid to the map (see `GeoMap.addMgrsGrid`) */
export const addMgrsGrid = (map: MgrsGridHost, options: MgrsGridOptions = {}): MgrsGrid => {
  const { color = '#7a2f2f', width = 1, opacity = 0.8, labels = true } = options;
  const lines = map.addLines({ data: [], color, width, opacity });
  const labelLayer = labels
    ? map.addSymbols<MgrsGridLabel>({
        data: [],
        text: (p) => p.text,
        size: (p) => (p.name ? 18 : 12),
        color,
        haloColor: '#ffffff',
        haloWidth: 1.5,
        overlap: 'allow',
      })
    : undefined;
  const label = (text: string, kind: number): MgrsGridLabel => ({ text, name: kind === GridLabelKind.Name });
  const state: {
    spacing: number;
    drawn: boolean;
    zones?: ReturnType<typeof featuresOf<MgrsGridLabel>>;
    unfollow?: () => void;
    removed: boolean;
  } = { spacing: 0, drawn: false, removed: false };
  /** The view's lines; far out the zones of the whole Earth, the same for every view: made once, and not set again
   * while the view stays that far */
  const draw = () => {
    const spacing = mgrsGridSpacing(map.metersPerPixel() ?? Number.NaN);

    if (spacing === 0 && state.drawn && state.spacing === 0) return;

    if (spacing === 0) state.zones ??= featuresOf(mgrsGridZones(), label);

    const next = spacing === 0 && state.zones ? state.zones : featuresOf(mgrsGridLines(...viewOf(map)), label);

    state.spacing = next.spacing;
    state.drawn = true;
    lines.setData(next.lines);
    labelLayer?.setData(next.points);
  };
  const ready = loadGrids(map.coordinateGridsUrl).then(() => {
    if (state.removed) return;

    draw();
    state.unfollow = followView(map, draw);
  });

  return {
    lines,
    labels: labelLayer,
    get spacing() {
      return state.spacing;
    },
    ready,
    remove() {
      state.unfollow?.();
      state.removed = true;
      lines.remove();
      labelLayer?.remove();
    },
  };
};

/** @internal Adds a CRS's grid to the map (see `GeoMap.addCrsGrid`) */
export const addCrsGrid = (map: CrsGridHost, options: CrsGridOptions = {}): CrsGrid => {
  const { color = '#3b4a6b', width = 1, opacity = 0.7, labels = true } = options;
  const { crs: name = 'EPSG:2154' } = options;
  const crs = getCrs(name);
  const extent = options.extent ?? (typeof name === 'string' ? areaOfUse(name) : undefined);
  const style = typeof options.footprint === 'object' ? options.footprint : {};
  // The area's rectangle shaded and edged under the lines (added before them), straight in the CRS, bent on the map:
  // its data once the module has made it
  const footprint =
    extent && options.footprint
      ? {
          shade: map.addFills({ data: [], color: style.color ?? color, opacity: style.opacity ?? 0.1 }),
          edge: map.addLines({ data: [], color: style.color ?? color, width: width * 1.5, opacity }),
        }
      : undefined;
  const lines = map.addLines({ data: [], color, width, opacity });
  const labelLayer = labels
    ? map.addSymbols<CrsGridLabel>({
        data: [],
        text: (p) => p.text,
        size: 11,
        color,
        haloColor: '#ffffff',
        haloWidth: 1.5,
        anchor: (p) => p.anchor,
        overlap: 'allow',
      })
    : undefined;
  const state: {
    spacing: number;
    grid?: ProjectedGrid;
    unfollow?: () => void;
    area?: readonly [xmin: number, ymin: number, xmax: number, ymax: number];
    removed: boolean;
  } = { spacing: 0, removed: false };
  const draw = (grid: ProjectedGrid) => {
    const next = featuresOf(
      grid.lines(...viewOf(map)),
      (text, kind): CrsGridLabel => ({ text, anchor: kind === GridLabelKind.Northing ? 'left' : 'bottom-left' }),
    );

    state.spacing = next.spacing;
    lines.setData(next.lines);
    labelLayer?.setData(next.points);
  };
  const ready = loadGrids(map.coordinateGridsUrl).then(() => {
    if (state.removed) return;

    const bounds = extent && new Float64Array(extent);
    const code = typeof name === 'string' && isBuiltInCrs(name) ? epsgCode(name) : undefined;
    // A built-in CRS converted by the grids module itself; another (an application's) called back
    const grid =
      code === undefined
        ? ProjectedGrid.ofPage(
            (points: Float64Array, inverse: boolean) => (inverse ? inverseMany(crs, points) : forwardMany(crs, points)),
            bounds,
            options.spacing,
          )
        : ProjectedGrid.ofEpsg(code, bounds, options.spacing);
    const [xmin, ymin, xmax, ymax] = grid.area() ?? [];
    const ring = footprint && grid.footprint();

    state.grid = grid;
    if (xmin !== undefined && ymin !== undefined && xmax !== undefined && ymax !== undefined) {
      state.area = [xmin, ymin, xmax, ymax];
    }
    if (footprint && ring) {
      const coordinates = positions(ring);

      footprint.shade.setData([
        { type: 'Feature', geometry: { type: 'Polygon', coordinates: [coordinates] }, properties: {} },
      ]);
      footprint.edge.setData([{ type: 'Feature', geometry: { type: 'LineString', coordinates }, properties: {} }]);
    }
    draw(grid);
    state.unfollow = followView(map, () => {
      draw(grid);
    });
  });

  return {
    lines,
    labels: labelLayer,
    get spacing() {
      return state.spacing;
    },
    get area() {
      return state.area;
    },
    footprint,
    ready,
    remove() {
      state.unfollow?.();
      state.removed = true;
      lines.remove();
      labelLayer?.remove();
      footprint?.shade.remove();
      footprint?.edge.remove();
      state.grid?.free();
    },
  };
};

/** Where a CRS's grid north points at a position, the view's center by default */
export const gridNorthOf = (map: Pick<GeoMap, 'getCamera'>, crs: CrsLike, lonLat?: LonLat): number =>
  gridNorth(crs, lonLat ?? map.getCamera().center);
