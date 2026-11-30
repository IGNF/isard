/** The scale bar: a round length (1, 2 or 5 times a power of ten) and its width on the map, at its center */

import type { GeoMap } from '../map.ts';
import type { Control } from './controls.ts';

export interface ScaleOptions {
  /** Longest bar, CSS pixels (default 100) */
  maxWidth?: number;
}

/** The round length shown for at most `metres` (1, 2 or 5 times a power of ten). Written twice until the widgets'
 * slice: `isard_layers::coordinate_grids::crs::round_length` is the same rule, for the CRS grids' steps; both go to
 * `isard-widgets` (slice 25 of the migration), the scale not loading the grids' module for it */
export const roundLength = (metres: number): number => {
  const power = 10 ** Math.floor(Math.log10(metres));
  const step = [5, 2, 1].find((s) => s * power <= metres) ?? 1;

  return step * power;
};

/** A length for its label: metres under 1 km, kilometres from there */
export const lengthLabel = (metres: number): string => (metres >= 1000 ? `${metres / 1000} km` : `${metres} m`);

/** A bar of a round length at the center of the map, updated as it moves; hidden where the center sees no ground */
export class ScaleControl implements Control {
  private readonly maxWidth: number;
  private stopListening: (() => void) | undefined;

  constructor(options: ScaleOptions = {}) {
    this.maxWidth = options.maxWidth ?? 100;
  }

  onAdd(map: GeoMap): HTMLElement {
    const element = document.createElement('div');

    element.className = 'isard-ctrl-scale';
    element.setAttribute('aria-hidden', 'true');

    const update = () => {
      const perPixel = map.metersPerPixel();

      element.hidden = perPixel === undefined || !(perPixel > 0);
      if (element.hidden || perPixel === undefined) return;

      const length = roundLength(perPixel * this.maxWidth);

      element.style.width = `${Math.round(length / perPixel)}px`;
      element.textContent = lengthLabel(length);
    };
    const offs = [map.on('move', update), map.on('resize', update), map.on('idle', update)];

    this.stopListening = () => {
      offs.forEach((off) => {
        off();
      });
    };
    update();

    return element;
  }

  onRemove(): void {
    this.stopListening?.();
    this.stopListening = undefined;
  }
}
