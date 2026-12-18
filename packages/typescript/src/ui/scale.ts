/** The scale bar: a round length (1, 2 or 5 times a power of ten) and its width on the map, at its center; the map
 * module computes both and the text (`isard_widgets::scale`), this control draws them */

import { lengthLabel, scaleBar } from '../map/module.api.ts';
import type { GeoMap } from '../map.ts';
import type { Control } from './controls.ts';

export interface ScaleOptions {
  /** Longest bar, CSS pixels (default 100) */
  maxWidth?: number;
}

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
      const bar = scaleBar(map.metersPerPixel() ?? Number.NaN, this.maxWidth);

      element.hidden = Number.isNaN(bar.width);
      if (element.hidden) return;

      element.style.width = `${bar.width}px`;
      element.textContent = lengthLabel(bar.length);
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
