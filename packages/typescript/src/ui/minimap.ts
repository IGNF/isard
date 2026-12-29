/**
 * The minimap: a second map in a corner, flat and a few levels out, following the map and outlining what it shows;
 * a click on it takes the map there.
 */

import type { FeatureCollection } from '../data/features.ts';
import { minimapOutline, minimapView } from '../map/module.api.ts';
import { GeoMap } from '../map.ts';
import type { Basemap } from '../types.ts';
import { defined } from '../util/defined.ts';
import type { Control } from './controls.ts';

export interface MinimapOptions {
  /** Its basemap (default 'ign-plan-grey', light under the outline) */
  basemap?: Basemap;
  /** Levels out from the map (default 4) */
  zoomOffset?: number;
  /** Side, CSS pixels (default 160) */
  size?: number;
  /** The outline of the view (default '#e3342f') */
  color?: string;
}

/** The outline of what `map` shows, as lines for the minimap: the ring `minimapOutline` closes round its bounds */
const outline = (map: GeoMap): FeatureCollection => {
  const ring = minimapOutline(...map.getBounds());
  const corners = [0, 2, 4, 6, 8].map((i): [number, number] => [ring[i] ?? 0, ring[i + 1] ?? 0]);

  return {
    type: 'FeatureCollection',
    features: [{ type: 'Feature', properties: {}, geometry: { type: 'Polygon', coordinates: [corners] } }],
  };
};

/** A flat map a few levels out, following the map, the view outlined on it */
export class MinimapControl implements Control {
  private readonly options: Required<MinimapOptions>;
  private stop: (() => void) | undefined;

  constructor(options: MinimapOptions = {}) {
    this.options = { basemap: 'ign-plan-grey', zoomOffset: 4, size: 160, color: '#e3342f', ...defined(options) };
  }

  onAdd(map: GeoMap): HTMLElement {
    const { basemap, zoomOffset, size, color } = this.options;
    const element = document.createElement('div');
    const state: { mini?: GeoMap; removed: boolean; offs: (() => void)[] } = { removed: false, offs: [] };

    element.className = 'isard-ctrl-minimap';
    element.style.width = `${size}px`;
    element.style.height = `${size}px`;
    element.setAttribute('aria-hidden', 'true');

    // The minimap's view and outline are the widgets' (`isard_widgets::minimap`), in the map module
    const cameraOf = () => {
      const { center, zoom } = map.getCamera();

      return minimapView(center, zoom, zoomOffset);
    };

    GeoMap.create(element, {
      ...cameraOf(),
      basemap,
      projection: 'mercator',
      interactive: false,
      attributionControl: false,
      ...(map.assetsUrl && { assetsUrl: map.assetsUrl }),
    }).then(
      (mini) => {
        if (state.removed) {
          mini.destroy();

          return;
        }

        state.mini = mini;

        const view = mini.addLines({ data: outline(map), color, width: 2 });
        const follow = () => {
          mini.setCamera(cameraOf());
          view.setData(outline(map));
        };

        state.offs.push(map.on('move', follow), map.on('resize', follow));
        // Not interactive (no gestures, no events): its clicks read on its element
        const click = (e: MouseEvent) => {
          const box = element.getBoundingClientRect();
          const lonLat = mini.unproject([e.clientX - box.left, e.clientY - box.top]);

          if (lonLat) map.easeTo({ center: lonLat });
        };

        element.addEventListener('click', click);
        state.offs.push(() => element.removeEventListener('click', click));
        follow();
      },
      (error: unknown) => console.warn('isard: minimap', error),
    );

    this.stop = () => {
      state.removed = true;
      state.offs.forEach((off) => {
        off();
      });
      state.mini?.destroy();
    };

    return element;
  }

  onRemove(): void {
    this.stop?.();
    this.stop = undefined;
  }
}
