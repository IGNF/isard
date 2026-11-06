/** What the pages of the examples share */
import { GeoMap } from 'isard';
import type { IsardMapElement } from 'isard/element';

// `?renderer=webgl2` (or `webgpu`) in an example's address: its maps drawn through that renderer, the WebGL2 fallback
// tried where WebGPU misbehaves (#288); the React and web component versions make theirs through `GeoMap.create` too
const askedRenderer = new URLSearchParams(location.search).get('renderer');

if (askedRenderer === 'webgl2' || askedRenderer === 'webgpu') {
  const create = GeoMap.create.bind(GeoMap);

  GeoMap.create = (container, options = {}) => create(container, { ...options, renderer: askedRenderer });
}

/** The element of an id; with a type (`HTMLInputElement`…), checked to be one */
export function element(id: string): HTMLElement;
export function element<T extends HTMLElement>(id: string, type: abstract new () => T): T;
export function element(id: string, type: abstract new () => HTMLElement = HTMLElement): HTMLElement {
  const found = document.getElementById(id);

  if (!found) throw new Error(`#${id} missing from the page`);
  if (!(found instanceof type)) throw new Error(`#${id} is not a ${type.name}`);

  return found;
}

/** The page's map element, `<isard-map>`: the examples' web component versions (`examples/element`) */
export const mapElement = (): IsardMapElement => {
  const found = document.querySelector('isard-map');

  if (!found) throw new Error('<isard-map> missing from the page');

  return found;
};

// On a phone the panel's title folds and unfolds it (page.css), the map left free under the fingers; the panels the
// React examples render too, found when tapped
document.addEventListener('click', (event) => {
  const title = event.target instanceof Element ? event.target.closest('.panel > h1') : null;

  title?.parentElement?.classList.toggle('folded');
});
