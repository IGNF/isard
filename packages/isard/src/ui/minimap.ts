/**
 * The minimap: a second map in a corner, flat and a few levels out, following the map and outlining what it shows;
 * a click on it takes the map there.
 */

import type { FeatureCollection } from '../layers/features.ts';
import { GeoMap } from '../map.ts';
import type { Basemap } from '../types.ts';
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

/** The outline of `[west, south, east, north]` */
const outline = ([west, south, east, north]: [number, number, number, number]): FeatureCollection => ({
  type: 'FeatureCollection',
  features: [
    {
      type: 'Feature',
      properties: {},
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [west, south],
            [east, south],
            [east, north],
            [west, north],
            [west, south],
          ],
        ],
      },
    },
  ],
});

/** A flat map a few levels out, following the map, the view outlined on it */
export class MinimapControl implements Control {
  private readonly options: Required<MinimapOptions>;
  private stop: (() => void) | undefined;

  constructor(options: MinimapOptions = {}) {
    this.options = { basemap: 'ign-plan-grey', zoomOffset: 4, size: 160, color: '#e3342f', ...options };
  }

  onAdd(map: GeoMap): HTMLElement {
    const { basemap, zoomOffset, size, color } = this.options;
    const element = document.createElement('div');
    const state: { mini?: GeoMap; removed: boolean; offs: (() => void)[] } = { removed: false, offs: [] };

    element.className = 'isard-ctrl-minimap';
    element.style.width = `${size}px`;
    element.style.height = `${size}px`;
    element.setAttribute('aria-hidden', 'true');

    const cameraOf = () => {
      const { center, zoom } = map.getCamera();

      return { center, zoom: Math.max(0, zoom - zoomOffset), pitch: 0, bearing: 0 };
    };

    GeoMap.create(element, {
      ...cameraOf(),
      basemap,
      projection: 'mercator',
      interactive: false,
      attributionControl: false,
    }).then(
      (mini) => {
        if (state.removed) {
          mini.destroy();

          return;
        }

        state.mini = mini;

        const view = mini.addLines({ data: outline(map.getBounds()), color, width: 2 });
        const follow = () => {
          mini.setCamera(cameraOf());
          view.setData(outline(map.getBounds()));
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
