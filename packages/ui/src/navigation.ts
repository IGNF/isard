/** The zoom buttons and the compass. */

import { type Control, type CrsLike, controlButton, type GeoMap } from 'isard';
import { defined } from './defined.ts';
import { styleWidgets } from './style-sheet.ts';

/** Radians of a degree */
const RAD = Math.PI / 180;

const svg = (body: string) =>
  `<svg width="29" height="29" viewBox="0 0 29 29" fill="currentColor" aria-hidden="true">${body}</svg>`;
const PLUS = svg(
  '<path d="M14.5 8.5a1 1 0 0 1 1 1v4h4a1 1 0 0 1 0 2h-4v4a1 1 0 0 1-2 0v-4h-4a1 1 0 0 1 0-2h4v-4a1 1 0 0 1 1-1z"/>',
);
const MINUS = svg('<path d="M9.5 13.5h10a1 1 0 0 1 0 2h-10a1 1 0 0 1 0-2z"/>');
/** Needle: red half to the north, grey half to the south */
const COMPASS = svg(
  '<path d="M10.5 14 14.5 6.5 18.5 14z" fill="#e3342f"/><path d="M10.5 15 14.5 22.5 18.5 15z" fill="currentColor" opacity="0.5"/>',
);

export interface NavigationOptions {
  /** Zoom in and out buttons (default true) */
  showZoom?: boolean;
  /** Compass turning with the bearing; a click faces north and levels the view (default true) */
  showCompass?: boolean;
  /** The compass also tilts with the pitch (default false) */
  visualizePitch?: boolean;
  /** A click on the compass faces this CRS's grid north at the view's center (`'EPSG:2154'`: Lambert-93's), not true
   * north */
  north?: CrsLike;
}

/** Zoom buttons and compass */
export class NavigationControl implements Control {
  private readonly options: Required<NavigationOptions>;
  private stopListening: (() => void) | undefined;

  constructor(options: NavigationOptions = {}) {
    this.options = {
      showZoom: true,
      showCompass: true,
      visualizePitch: false,
      north: 'EPSG:4326',
      ...defined(options),
    };
  }

  onAdd(map: GeoMap): HTMLElement {
    styleWidgets(map);

    const group = document.createElement('div');

    group.className = 'isard-ctrl-group';

    const zoomBy = (delta: number) => map.easeTo({ zoom: map.getCamera().zoom + delta }, 300);

    if (this.options.showZoom) {
      group.append(
        controlButton('isard-ctrl-zoom-in', 'Zoom in', PLUS, () => zoomBy(1)),
        controlButton('isard-ctrl-zoom-out', 'Zoom out', MINUS, () => zoomBy(-1)),
      );
    }
    if (this.options.showCompass) {
      const compass = controlButton('isard-ctrl-compass', 'Reset bearing to north', COMPASS, () =>
        map.easeTo(
          { bearing: this.options.north === 'EPSG:4326' ? 0 : map.gridNorth(this.options.north), pitch: 0 },
          300,
        ),
      );
      const needle = compass.firstElementChild;
      const turn = () => {
        if (!(needle instanceof SVGElement)) return;

        const { bearing, pitch } = map.getCamera();

        // Seen from above when tilted: the needle lies back with the ground, squashed by cos(pitch), and larger by its
        // root (MapLibre's `NavigationControl`)
        needle.style.transform = this.options.visualizePitch
          ? `scale(${1 / Math.cos(pitch * RAD) ** 0.5}) rotateX(${pitch}deg) rotateZ(${-bearing}deg)`
          : `rotate(${-bearing}deg)`;
      };

      turn();
      this.stopListening = map.on('move', turn);
      group.append(compass);
    }

    return group;
  }

  onRemove(): void {
    this.stopListening?.();
    this.stopListening = undefined;
  }
}
