/**
 * The search bar: places suggested as the user types (the Géoplateforme's geocoding by default, or yours), the map
 * flying to the one picked. A combobox for screen readers: arrows move in the list, Enter picks, Escape closes.
 */

import {
  type Control,
  type CrsLike,
  fromMgrs,
  type GeocodedPlace,
  type GeoMap,
  geoplateformeGeocode,
  getCrs,
  prepareServices,
} from 'isard';
import { styleWidgets } from './style-sheet.ts';

export interface SearchOptions {
  /** The places of a text (default: the Géoplateforme's geocoding, France) */
  geocode?: (text: string, signal: AbortSignal) => Promise<GeocodedPlace[]>;
  /** What a pick does (default: a flight there, closer for an address than for a place) */
  onSelect?: (place: GeocodedPlace, map: GeoMap) => void;
  /** Default 'Search a place' */
  placeholder?: string;
  /** Suggestions shown at most (default 8) */
  maxResults?: number;
  /** The CRS of coordinates typed as two numbers past degrees (`652000 6862000`; default `'EPSG:2154'`, Lambert-93);
   * two numbers within degrees are a longitude and a latitude */
  crs?: CrsLike;
}

/** Two numbers typed (separated by spaces, a comma or a semicolon; decimal commas read): a place there, in degrees or
 * in `crs`; or an MGRS position (`31U DQ 48252 11954`): the middle of its square */
export const typedCoordinates = (text: string, crs: CrsLike = 'EPSG:2154'): GeocodedPlace | undefined => {
  if (/^\s*\d{1,2}\s*[C-HJ-NP-X]\s*[A-HJ-NP-Z][A-HJ-NP-V]/i.test(text)) {
    try {
      return { label: `${text.trim().toUpperCase()} (MGRS)`, lonLat: fromMgrs(text).lonLat, kind: 'coordinates' };
    } catch {
      return undefined;
    }
  }

  // A comma alone separates two numbers that have their decimal point (`2.35,48.85`), or two of 5 digits or more, a
  // CRS's metres (`652000,6862000`); else it is a decimal comma
  const apart = /^\s*(-?\d+\.\d+|-?\d{5,}),(-?\d+\.\d+|-?\d{5,})\s*$/.exec(text);
  const parts = (apart ? `${apart[1]} ${apart[2]}` : text)
    .trim()
    .split(/\s*[;\s]\s*|,\s+/)
    .filter(Boolean)
    .map((p) => Number(p.replace(',', '.')));
  const [a, b] = parts;

  if (parts.length !== 2 || a === undefined || b === undefined || !Number.isFinite(a) || !Number.isFinite(b)) {
    return undefined;
  }
  if (Math.abs(a) <= 180 && Math.abs(b) <= 90) return { label: `${a}, ${b}`, lonLat: [a, b], kind: 'coordinates' };

  const [lon = 0, lat = 0] = getCrs(crs).inverse([a, b]);

  if (!Number.isFinite(lon) || !Number.isFinite(lat) || Math.abs(lat) > 90) return undefined;

  // A CRS of the application's own has no name to say
  const name = typeof crs !== 'string' ? '' : ` (${crs === 'EPSG:2154' ? 'Lambert-93' : crs})`;

  return {
    label: `${a} ${b}${name}`,
    lonLat: [lon, lat],
    kind: 'coordinates',
  };
};

/** Milliseconds of typing before the text is looked up */
const DEBOUNCE_MS = 250;

/** The default pick: a flight to the place, an address seen closer than a town */
const flyThere = (place: GeocodedPlace, map: GeoMap) =>
  map.flyTo({ center: place.lonLat, zoom: place.kind === 'place' ? 14 : 17 });

/** A text box and the places it suggests, in a corner of the map */
export class SearchControl implements Control {
  private readonly options: SearchOptions;
  private stop: (() => void) | undefined;

  constructor(options: SearchOptions = {}) {
    this.options = options;
  }

  onAdd(map: GeoMap): HTMLElement {
    styleWidgets(map);

    const { geocode, onSelect = flyThere, placeholder = 'Search a place', maxResults = 8 } = this.options;
    const lookUp = geocode ?? ((text: string, signal: AbortSignal) => geoplateformeGeocode(text, { signal }));
    const element = document.createElement('div');
    const input = document.createElement('input');
    const list = document.createElement('ul');
    const listId = `isard-search-${Math.random().toString(36).slice(2)}`;
    const state: {
      places: GeocodedPlace[];
      active: number;
      timer?: ReturnType<typeof setTimeout>;
      query?: AbortController;
    } = { places: [], active: -1 };

    element.className = 'isard-ctrl-search';
    input.type = 'search';
    input.placeholder = placeholder;
    input.setAttribute('role', 'combobox');
    input.setAttribute('aria-label', placeholder);
    input.setAttribute('aria-autocomplete', 'list');
    input.setAttribute('aria-controls', listId);
    input.setAttribute('aria-expanded', 'false');
    list.id = listId;
    list.setAttribute('role', 'listbox');
    list.setAttribute('aria-label', placeholder);
    list.hidden = true;
    element.append(input, list);

    const show = () => {
      list.replaceChildren(
        ...state.places.map((place, i) => {
          const item = document.createElement('li');

          item.id = `${listId}-${i}`;
          item.setAttribute('role', 'option');
          item.setAttribute('aria-selected', String(i === state.active));
          item.textContent = place.label;
          // Before the input's blur
          item.addEventListener('pointerdown', (e) => {
            e.preventDefault();
            pick(i);
          });

          return item;
        }),
      );
      list.hidden = state.places.length === 0;
      input.setAttribute('aria-expanded', String(!list.hidden));
      if (state.active >= 0) input.setAttribute('aria-activedescendant', `${listId}-${state.active}`);
      else input.removeAttribute('aria-activedescendant');
    };
    const close = () => {
      // Nothing opens the list again: neither the text still to look up nor the answer awaited
      clearTimeout(state.timer);
      state.query?.abort();
      state.places = [];
      state.active = -1;
      show();
    };
    const pick = (i: number) => {
      const place = state.places[i];

      if (!place) return;
      input.value = place.label;
      close();
      onSelect(place, map);
    };
    const search = () => {
      state.query?.abort();

      const query = new AbortController();

      state.query = query;
      // Coordinates typed: the place they name first, then what the geocoding finds
      const typed = typedCoordinates(input.value, this.options.crs);
      const suggest = (places: GeocodedPlace[]) => {
        state.places = [...(typed ? [typed] : []), ...places].slice(0, maxResults);
        state.active = -1;
        show();
      };

      // Its place needs no service: shown at once, and kept if the lookup fails
      if (typed) suggest([]);
      lookUp(input.value, query.signal).then(
        (places) => {
          if (query.signal.aborted) return;
          suggest(places);
        },
        (error: unknown) => {
          if (query.signal.aborted) return;
          console.warn('isard: search', error);
          // The places of the text before: no longer what is typed
          suggest([]);
        },
      );
    };

    // The services module loaded before the first text is looked up, so that its first suggestion never waits for it:
    // at idle once the map has drawn, or as the box is focused if that comes first. A failed load fails the first
    // lookup too, reported there (`search`'s warning)
    if (!geocode) {
      map.whenIdle().then(
        () => {
          // Taken off the map, or the map destroyed, meanwhile
          if (this.stop) prepareServices();
        },
        // The GPU lost for good, reported by the map: loaded as the box is focused
        () => undefined,
      );
      input.addEventListener('focus', prepareServices, { once: true });
    }
    input.addEventListener('input', () => {
      clearTimeout(state.timer);
      state.timer = setTimeout(search, DEBOUNCE_MS);
    });
    input.addEventListener('keydown', (e) => {
      const count = state.places.length;

      if (e.key === 'ArrowDown' && count > 0) state.active = (state.active + 1) % count;
      else if (e.key === 'ArrowUp' && count > 0) {
        // From none, to the last
        state.active = state.active <= 0 ? count - 1 : state.active - 1;
      } else if (e.key === 'Enter') pick(Math.max(0, state.active));
      else if (e.key === 'Escape') close();
      else return;
      e.preventDefault();
      show();
    });
    input.addEventListener('blur', close);
    // The map's keys (arrows, +, -) are not the input's
    element.addEventListener('keydown', (e) => e.stopPropagation());

    this.stop = () => {
      clearTimeout(state.timer);
      state.query?.abort();
    };

    return element;
  }

  onRemove(): void {
    this.stop?.();
    this.stop = undefined;
  }
}
