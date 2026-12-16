/**
 * The coordinate grids over the map: the MGRS grid (`GeoMap.addMgrsGrid`, #263) and a projected CRS's grid
 * (`GeoMap.addCrsGrid`, Lambert-93's kilometric grid by default). Which lines and labels a view shows is computed by
 * the coordinate grids module (`isard-layers::coordinate_grids`, through `bindings/coordinate-grids`), fetched with the
 * first grid, in one call a view; here only their layers: a line layer and a symbol layer each, their data made again
 * as the camera stops.
 */

import type { FillLayer, LineLayer } from '../data/features.api.ts';
import type { Feature } from '../data/features.ts';
import { compileModule } from '../engine-loader.ts';
import {
  areaOfUse,
  type CrsLike,
  epsgCode,
  forwardMany,
  getCrs,
  inverseMany,
  isBuiltInCrs,
} from '../geodesy/geodesy.api.ts';
import type { GeoMap } from '../map.ts';
import type { LonLat } from '../types.ts';
import {
  type GridDrawing,
  GridLabelKind,
  initSync,
  mgrsGridLines,
  mgrsGridSpacing,
  mgrsGridZones,
  ProjectedGrid,
} from '../wasm/isard_coordinate_grids.js';
import type { SymbolLayer } from './symbols.api.ts';

export interface MgrsGridOptions {
  /** Default `'#7a2f2f'` */
  color?: string;
  /** CSS pixels (default 1) */
  width?: number;
  /** 0 to 1 (default 0.8) */
  opacity?: number;
  /** The zones', squares' and lines' names (default true) */
  labels?: boolean;
}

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

/** A label of the MGRS grid: its text, larger for a zone's or a square's name than for a line's kilometres */
export interface MgrsGridLabel {
  text: string;
  name: boolean;
}

/** What a grid needs of the map */
export type MgrsGridHost = Pick<
  GeoMap,
  'getBounds' | 'metersPerPixel' | 'addLines' | 'addSymbols' | 'on' | 'coordinateGridsUrl'
>;
export type CrsGridHost = MgrsGridHost & Pick<GeoMap, 'addFills'>;

export interface CrsGridOptions {
  /** The CRS (default `'EPSG:2154'`, Lambert-93) */
  crs?: CrsLike;
  /** The step between two lines, in the CRS's units (default: fitted to the zoom, some 150 CSS pixels) */
  spacing?: number;
  /** Default `'#3b4a6b'` */
  color?: string;
  /** CSS pixels (default 1) */
  width?: number;
  /** 0 to 1 (default 0.7) */
  opacity?: number;
  /** The lines' coordinates written along the view's west and south edges (default true) */
  labels?: boolean;
  /** The area the lines stay in, `[west, south, east, north]` in degrees (default: the CRS's area of use, Lambert-93's
   * for Lambert-93; none for another CRS, the lines then over the whole view) */
  extent?: [west: number, south: number, east: number, north: number];
  /** That area's rectangle in the CRS shaded and edged under the lines, bent as the map draws it: `true`, or its color
   * (default the grid's) and the shade's opacity (default 0.1). Nothing without an area */
  footprint?: boolean | { color?: string; opacity?: number };
}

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

/** A CRS grid label's text and where it stands of its point */
export interface CrsGridLabel {
  text: string;
  anchor: 'bottom-left' | 'left';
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

/** The coordinate grids module, fetched and compiled once for the page */
let loaded: Promise<void> | undefined;

/** The coordinate grids module ready: fetched from `url` the first time (a failed fetch is tried again by the next
 * grid) */
const loadGrids = (url: string | URL): Promise<void> => {
  loaded ??= compileModule(url, 'the coordinate grids module').then(
    (module) => {
      initSync({ module });
    },
    (error: unknown) => {
      loaded = undefined;
      throw error;
    },
  );

  return loaded;
};

/** The view a grid is drawn for: its bounds and its metres a pixel (NaN when the map does not say) */
const viewOf = (map: Pick<GeoMap, 'getBounds' | 'metersPerPixel'>) =>
  [...map.getBounds(), map.metersPerPixel() ?? Number.NaN] as const;

/** Adds the MGRS grid to the map (see `GeoMap.addMgrsGrid`) */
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
  const state: { spacing: number; drawn: boolean; zones?: ReturnType<typeof featuresOf<MgrsGridLabel>> } = {
    spacing: 0,
    drawn: false,
  };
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
  const ready = loadGrids(map.coordinateGridsUrl).then(draw);
  const off = map.on('moveend', () => {
    if (state.drawn) draw();
  });

  return {
    lines,
    labels: labelLayer,
    get spacing() {
      return state.spacing;
    },
    ready,
    remove() {
      off();
      lines.remove();
      labelLayer?.remove();
    },
  };
};

/** Adds a CRS's grid to the map (see `GeoMap.addCrsGrid`) */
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
  });
  const off = map.on('moveend', () => {
    if (state.grid) draw(state.grid);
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
      off();
      state.removed = true;
      lines.remove();
      labelLayer?.remove();
      footprint?.shade.remove();
      footprint?.edge.remove();
      state.grid?.free();
    },
  };
};
