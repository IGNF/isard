/**
 * Military symbols (#266): points drawn as the standard symbols of their SIDC (NATO APP-6, MIL-STD-2525: the letters
 * of 2525B and C, the digits of 2525D and E, APP-6D and E), built by milsymbol (MIT) into the map's icons, then placed
 * as labels are: decluttered, standing at their height, their anchor (the frame's center, or the headquarters staff's
 * foot) on their point. milsymbol is the application's, handed over (`milsymbol`): isard imports none, so it comes from
 * the application's bundle (on a closed network too) or, in a page without one, from wherever the page loads it.
 */

import type { SymbolLayer } from '../cartography/symbols.api.ts';
import { type FeatureData, featuresOf, type Properties, type Styled } from '../data/features.ts';
import type { GeoMap } from '../map.ts';
import { evaluate } from '../style/feature-values.ts';
import type { Overlap } from '../types.api.ts';
import type { Placement } from '../types.ts';

/** milsymbol's options of a symbol beside its code (its `SymbolOptions`): its fields, colors, size… */
export type MilsymbolOptions = Record<string, unknown>;

/** What isard uses of milsymbol: its default export (`import ms from 'milsymbol'`) */
export interface Milsymbol {
  Symbol: new (
    sidc: string,
    options: MilsymbolOptions,
  ) => {
    asCanvas(factor?: number): HTMLCanvasElement;
    getSize(): { width: number; height: number };
    getAnchor(): { x: number; y: number };
  };
}

export interface MilitarySymbolOptions<P = Properties> extends Placement {
  /** milsymbol (MIT): its default export, `import ms from 'milsymbol'` */
  milsymbol: Milsymbol;
  /** Point features */
  data: FeatureData<P>;
  /** Each point's symbol code: 15 letters (2525C, `SFGPUCI----D---`) or 20 digits (2525D, `10031000141211000000`) */
  sidc: Styled<string, P>;
  /** milsymbol's options of each symbol beside its code: its fields (`uniqueDesignation`, `higherFormation`,
   * `staffComments`…), its colors (`colorMode`, `fill`, `frame`, `monoColor`), its `direction`… */
  symbol?: (properties: P, index: number) => MilsymbolOptions;
  /** The symbols' size, milsymbol's: CSS pixels across the frame's icon (default 30) */
  size?: number;
  /** Metres over the ground they stand at (default 0) */
  height?: Styled<number, P>;
  /** As a label's (`SymbolStyle.overlap`): `false` (default) the symbols decluttered, the hidden ones shown as the
   * camera makes room */
  overlap?: Styled<Overlap, P>;
}

/** The points' symbols on the map: their layer, made again from new data or new options */
export interface MilitarySymbols<P = Properties> {
  readonly layer: SymbolLayer<P>;
  setData(data: FeatureData<P>): void;
  remove(): void;
}

/** What the symbols need of the map */
export type MilitaryHost = Pick<GeoMap, 'addSymbols' | 'addImage' | 'hasImage'>;

/** The device pixels per CSS pixel the symbols are drawn at: sharp on a dense screen */
const RATIO = 2;

/** An icon's name for a symbol: its code and options */
const nameOf = (sidc: string, options: MilsymbolOptions) => `isard-mil:${sidc}:${JSON.stringify(options)}`;

/** Draws a symbol into the map's icons, once; its offset from the icon's center to its anchor (CSS pixels) */
const iconOf = (
  map: MilitaryHost,
  ms: Milsymbol,
  sidc: string,
  options: MilsymbolOptions,
  offsets: Map<string, [number, number]>,
) => {
  const name = nameOf(sidc, options);
  const known = offsets.get(name);

  if (known && map.hasImage(name)) return { name, offset: known };

  const symbol = new ms.Symbol(sidc, options);
  const { width, height } = symbol.getSize();
  const anchor = symbol.getAnchor();
  const offset: [number, number] = [width / 2 - anchor.x, height / 2 - anchor.y];

  map.addImage(name, symbol.asCanvas(RATIO), { pixelRatio: RATIO });
  offsets.set(name, offset);

  return { name, offset };
};

/** Adds points drawn as their military symbols (see `MilitarySymbolOptions`) */
export const addMilitarySymbols = <P = Properties>(
  map: MilitaryHost,
  options: MilitarySymbolOptions<P>,
): MilitarySymbols<P> => {
  const { size = 30, height = 0, overlap = false, before } = options;
  const offsets = new Map<string, [number, number]>();
  // Each feature's icon, drawn when the data comes
  let icons: { name: string; offset: [number, number] }[] = [];
  const draw = (data: FeatureData<P>) => {
    icons = featuresOf(data).map((f, i) =>
      iconOf(
        map,
        options.milsymbol,
        evaluate(options.sidc, f.properties, i),
        { size, ...options.symbol?.(f.properties, i) },
        offsets,
      ),
    );
  };

  draw(options.data);

  const layer = map.addSymbols<P>({
    data: options.data,
    icon: (_, i) => icons[i]?.name ?? '',
    iconOffset: (_, i) => icons[i]?.offset ?? [0, 0],
    iconOverlap: overlap,
    height,
    ...(before ? { before } : {}),
  });

  return {
    layer,
    setData: (data) => {
      draw(data);
      layer.setData(data);
    },
    remove: () => layer.remove(),
  };
};
