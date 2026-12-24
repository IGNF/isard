/** The hand-written part of `isard/military` (the entry itself, `military.ts`, is made by `bun run api`): milsymbol,
 * the application's library, as the provider of the military symbols' images */

import type { MilitarySymbolProvider } from './defense/provider.api.ts';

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
