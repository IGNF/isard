/**
 * `isard/military` (#266): military symbols and tactical graphics. Points drawn as the standard symbols of their code
 * (APP-6, MIL-STD-2525), their images asked of the application's provider (the contract `MilitarySymbolProvider`:
 * a symbol code and a size in, an image and its anchor out); the lines and areas of a plan (boundaries, phase lines,
 * axes of advance, areas) from their code and control points.
 *
 * On the web the provider is milsymbol (MIT), the application's (`npm install milsymbol`), handed over by
 * `milsymbolProvider`: isard imports none, so it comes from the application's bundle (on a closed network too).
 *
 *   import ms from 'milsymbol';
 *
 *   import { addMilitarySymbols, addTacticalGraphics, milsymbolProvider, tacticalGraphic } from 'isard/military';
 *
 *   addMilitarySymbols(map, { provider: milsymbolProvider(ms), data: units, sidc: (p) => p.sidc });
 *   addTacticalGraphics(map, tacticalGraphic('10032500211101000000', [[5.6, 45.1], [5.8, 45.3]]));
 */

import type { MilitarySymbolProvider } from './defense/provider.api.ts';

export { addTacticalGraphics, type TacticalGraphics, type TacticalGraphicsOptions } from './defense/graphics.api.ts';
export {
  mergeTactical,
  type TacticalGraphic,
  type TacticalKind,
  type TacticalOptions,
  type TacticalProperties,
  tacticalGraphic,
  tacticalKind,
} from './defense/module.api.ts';
export type { MilitarySymbolImage, MilitarySymbolProvider } from './defense/provider.api.ts';
export { addMilitarySymbols, type MilitarySymbolOptions, type MilitarySymbols } from './defense/symbols.api.ts';

/** What isard uses of milsymbol: its default export (`import ms from 'milsymbol'`) */
export interface Milsymbol {
  Symbol: new (
    sidc: string,
    options: Record<string, unknown>,
  ) => {
    asCanvas(factor?: number): HTMLCanvasElement;
    getAnchor(): { x: number; y: number };
  };
}

/** milsymbol as the provider of the military symbols' images: each symbol drawn by milsymbol with its fields as
 * milsymbol's options (`uniqueDesignation`, `colorMode`, `direction`…), its anchor milsymbol's */
export const milsymbolProvider =
  (milsymbol: Milsymbol): MilitarySymbolProvider =>
  (sidc, size, fields) => {
    const symbol = new milsymbol.Symbol(sidc, { ...fields, size });
    const canvas = symbol.asCanvas(1);
    const { width, height } = canvas;
    const context = canvas.getContext('2d');

    if (!context || width === 0 || height === 0) return undefined;

    const anchor = symbol.getAnchor();

    return {
      width,
      height,
      anchorX: anchor.x,
      anchorY: anchor.y,
      rgba: context.getImageData(0, 0, width, height).data,
    };
  };
