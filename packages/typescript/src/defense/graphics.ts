/** Tactical graphics on the map (`addTacticalGraphics`): the lines, areas and labels of `tacticalGraphic`'s GeoJSON */

import type { SymbolLayer } from '../cartography/symbols.api.ts';
import type { FillLayer, LineLayer } from '../data/features.api.ts';
import type { GeoMap } from '../map.ts';
import type { TacticalGraphic, TacticalProperties } from './module.api.ts';

export interface TacticalGraphicsOptions {
  /** CSS pixels (default 2.5) */
  width?: number;
  /** The filled arrows' opacity (default 0.35) */
  fillOpacity?: number;
  /** The labels' size, CSS pixels (default 13) */
  textSize?: number;
}

/** Tactical graphics on the map: their layers, made again from new graphics by `setData` */
export interface TacticalGraphics {
  readonly areas: FillLayer<TacticalProperties>;
  /** The current graphics' lines, solid */
  readonly lines: LineLayer<TacticalProperties>;
  /** The planned graphics' lines, dashed */
  readonly planned: LineLayer<TacticalProperties>;
  readonly labels: SymbolLayer<TacticalProperties>;
  setData(graphic: TacticalGraphic): void;
  remove(): void;
}

/** What the graphics need of the map */
export type TacticalHost = Pick<GeoMap, 'addFills' | 'addLines' | 'addSymbols'>;

/** Adds tactical graphics (`tacticalGraphic`, `mergeTactical`): their arrows filled, their lines in their colors
 * (dashed when planned), their labels in their colors on a white halo */
export const addTacticalGraphics = (
  map: TacticalHost,
  graphic: TacticalGraphic,
  options: TacticalGraphicsOptions = {},
): TacticalGraphics => {
  const { width = 2.5, fillOpacity = 0.35, textSize = 13 } = options;
  const color = (p: TacticalProperties) => p.color;
  const areas = map.addFills<TacticalProperties>({ data: graphic.areas, color, opacity: fillOpacity });
  const lines = map.addLines<TacticalProperties>({ data: graphic.lines, color, width, filter: (p) => !p.planned });
  const planned = map.addLines<TacticalProperties>({
    data: graphic.lines,
    color,
    width,
    dash: [3, 2],
    filter: (p) => p.planned,
  });
  const labels = map.addSymbols<TacticalProperties>({
    data: graphic.labels,
    text: (p) => p.text,
    size: textSize,
    color,
    haloColor: '#fff',
    haloWidth: 2,
    overlap: 'allow',
  });

  return {
    areas,
    lines,
    planned,
    labels,
    setData: (next) => {
      areas.setData(next.areas);
      lines.setData(next.lines);
      planned.setData(next.lines);
      labels.setData(next.labels);
    },
    remove: () => {
      [areas, lines, planned, labels].forEach((layer) => {
        layer.remove();
      });
    },
  };
};
