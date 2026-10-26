/**
 * The search bar: places suggested as the user types (the Géoplateforme's geocoding by default, or yours), the map
 * flying to the one picked. A combobox for screen readers: arrows move in the list, Enter picks, Escape closes.
 */

import { type GeocodedPlace, geoplateformeGeocode } from '../geoplateforme.ts';
import type { GeoMap } from '../map.ts';
import type { Control } from './controls.ts';

export interface SearchOptions {
  /** The places of a text (default: the Géoplateforme's geocoding, France) */
  geocode?: (text: string, signal: AbortSignal) => Promise<GeocodedPlace[]>;
  /** What a pick does (default: a flight there, closer for an address than for a place) */
  onSelect?: (place: GeocodedPlace, map: GeoMap) => void;
  /** Default 'Search a place' */
  placeholder?: string;
  /** Suggestions shown at most (default 8) */
  maxResults?: number;
}

/** Milliseconds of typing before the text is looked up */
const DEBOUNCE_MS = 250;

/** The default pick: a flight to the place, an address seen closer than a town */
const flyThere = (place: GeocodedPlace, map: GeoMap) =>
  map.flyTo({ center: place.lonLat, zoom: place.kind === 'address' ? 17 : 14 });

/** A text box and the places it suggests, in a corner of the map */
export class SearchControl implements Control {
  private readonly options: SearchOptions;
  private stop: (() => void) | undefined;

  constructor(options: SearchOptions = {}) {
    this.options = options;
  }

  onAdd(map: GeoMap): HTMLElement {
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
      lookUp(input.value, query.signal).then(
        (places) => {
          if (query.signal.aborted) return;
          state.places = places.slice(0, maxResults);
          state.active = -1;
          show();
        },
        (error: unknown) => {
          if (!query.signal.aborted) console.warn('isard: search', error);
        },
      );
    };

    input.addEventListener('input', () => {
      clearTimeout(state.timer);
      state.timer = setTimeout(search, DEBOUNCE_MS);
    });
    input.addEventListener('keydown', (e) => {
      const count = state.places.length;

      if (e.key === 'ArrowDown' && count > 0) state.active = (state.active + 1) % count;
      else if (e.key === 'ArrowUp' && count > 0) state.active = (state.active - 1 + count) % count;
      else if (e.key === 'Enter') pick(Math.max(0, state.active));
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
