/** The coordinates under the pointer in a CRS (Lambert-93 by default), written in a corner, copied by a click */

import { type CrsLike, getCrs } from '../geodesy/crs.ts';
import { toMgrs, toUtm } from '../geodesy/geodesy.api.ts';
import type { GeoMap } from '../map.ts';
import type { Control } from './controls.ts';

export interface CoordinatesOptions {
  /** The CRS of the coordinates (default `'EPSG:2154'`, Lambert-93); `'EPSG:4326'`: longitude and latitude; `'MGRS'`:
   * an MGRS position (`31U DQ 48252 11954`); `'UTM'`: the zone's (`31N 448252 5411954`) */
  crs?: CrsLike | 'MGRS' | 'UTM';
  /** Its name in the corner (default `'Lambert-93'` for EPSG:2154, else none) */
  label?: string;
  /** Decimals of a projected CRS's coordinates (default 0: metres); of degrees, 6 */
  decimals?: number;
}

/** A number written with spaces between its thousands, `decimals` after its point */
const number = (value: number, decimals: number) =>
  value.toLocaleString('fr-FR', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });

/** The pointer's position in a CRS, updated as it moves over the map; a click on the control copies it */
export class CoordinatesControl implements Control {
  private readonly options: CoordinatesOptions;
  private stopListening: (() => void) | undefined;

  constructor(options: CoordinatesOptions = {}) {
    this.options = options;
  }

  onAdd(map: GeoMap): HTMLElement {
    const name = this.options.crs ?? 'EPSG:2154';
    const military = name === 'MGRS' || name === 'UTM';
    const crs = getCrs(military ? 'EPSG:4326' : name);
    const geographic = name === 'EPSG:4326';
    const decimals = this.options.decimals ?? (geographic ? 6 : 0);
    const label = this.options.label ?? (name === 'EPSG:2154' ? 'Lambert-93' : '');
    const element = document.createElement('button');

    element.type = 'button';
    element.className = 'isard-ctrl-coordinates';
    element.title = 'Copy the coordinates';
    element.textContent = label;

    const write = ([lon, lat]: [number, number]) => {
      if (military) {
        let text = '';

        try {
          const utm = toUtm([lon, lat]);

          text =
            name === 'MGRS'
              ? toMgrs([lon, lat])
              : `${utm.zone}${utm.hemisphere} ${Math.round(utm.easting)} ${Math.round(utm.northing)}`;
        } catch {
          // The polar caps: none
        }
        element.textContent = `${name} ${text || '–'}`;
        element.dataset.value = text;

        return;
      }

      const [x = 0, y = 0] = geographic ? [lon, lat] : crs.forward([lon, lat]);

      element.textContent = `${label ? `${label} ` : ''}${geographic ? 'lon' : 'X'} ${number(x, decimals)}  ${geographic ? 'lat' : 'Y'} ${number(y, decimals)}`;
      element.dataset.value = `${x.toFixed(decimals)} ${y.toFixed(decimals)}`;
    };

    element.addEventListener('click', () => {
      const value = element.dataset.value;

      if (value) void navigator.clipboard?.writeText(value).catch(() => undefined);
    });
    this.stopListening = map.on('hover', ({ lonLat }) => {
      if (lonLat) write(lonLat);
    });

    return element;
  }

  onRemove(): void {
    this.stopListening?.();
    this.stopListening = undefined;
  }
}
