/** The credits of the data shown, in a corner of the map. */

import type { GeoMap } from '../map.ts';
import { type Control, controlButton } from './control.ts';
import { creditNodes } from './credit-html.ts';

const INFO =
  '<svg width="20" height="20" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true"><path fill-rule="evenodd" ' +
  'd="M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14zm-1 5.5h2V14H9zM10 5.5a1.1 1.1 0 1 1 0 2.2 1.1 1.1 0 0 1 0-2.2z"/></svg>';

export interface AttributionOptions {
  /** Folded into a small (i) button that shows the text on click (default: when the map is narrower than 640 px) */
  compact?: boolean;
  /** Attributions shown after those of the map's sources, HTML allowed: text, links
   * (they open in a new tab), images; no style nor script */
  customAttribution?: string | string[];
}

/** Credits of the data shown: those of the map's basemap, hillshade and relief (OpenFreeMap and OpenStreetMap, IGN,
 * the Terrain Tiles…, followed as they change), then the page's own */
export class AttributionControl implements Control {
  private observer: ResizeObserver | undefined;
  private stopListening: (() => void) | undefined;

  constructor(private readonly options: AttributionOptions = {}) {}

  onAdd(map: GeoMap): HTMLElement {
    const element = document.createElement('div');

    element.className = 'isard-attrib';

    const inner = document.createElement('div');

    inner.className = 'isard-attrib-inner';

    const custom = this.options.customAttribution ?? [];
    const render = () => {
      const credits = [...map.attributions(), ...(typeof custom === 'string' ? [custom] : custom)];

      inner.replaceChildren(...creditNodes(credits.join(' | ')));
    };

    render();
    this.stopListening = map.onAttributionChange(render);

    const toggle = controlButton('isard-attrib-button', 'Toggle attribution', INFO, () =>
      toggle.setAttribute('aria-expanded', String(element.classList.toggle('isard-attrib-open'))),
    );

    toggle.setAttribute('aria-expanded', 'false');
    element.append(inner, toggle);

    const { compact } = this.options;

    if (compact !== undefined) {
      element.classList.toggle('isard-attrib-compact', compact);
    } else {
      // Follows the map's width; a narrowed map folds the text, starting closed
      const fold = () => {
        const narrow = map.getContainer().clientWidth < 640;

        if (narrow !== element.classList.contains('isard-attrib-compact')) {
          element.classList.remove('isard-attrib-open');
          toggle.setAttribute('aria-expanded', 'false');
        }
        element.classList.toggle('isard-attrib-compact', narrow);
      };

      fold();
      this.observer = new ResizeObserver(fold);
      this.observer.observe(map.getContainer());
    }

    return element;
  }

  onRemove(): void {
    this.observer?.disconnect();
    this.observer = undefined;
    this.stopListening?.();
    this.stopListening = undefined;
  }
}
