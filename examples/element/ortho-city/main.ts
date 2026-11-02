/**
 * An ortho on the city's roofs: the IGN's orthophotos draped on the roofs of the buildings of a vector basemap
 * (OpenFreeMap's Liberty, drawn as geometry by `vectors()`) around the Louvre. The orthophotos are a raster layer off
 * the ground (`ground: false`: its tiles load as the ground's would, drawn on the buildings only), laid on the faces
 * looking up (`drape`, `setDrape`), or on the walls too, the photos stretched down them. The same `drape` lays a raster
 * on extrusions (`addExtrusions`, `vectorTiles().extrusions()`) and on 3D Tiles.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type Drape, geoplateformeWmts, OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
// Off the ground: drawn on the buildings it is draped on only
const ortho = map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }));
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });
// The buildings with roofs generated from their outlines (the tiles have no roof shapes), the photos on them
const city = tiles.vectors({ roofs: 'generated', drape: { raster: ortho } });

// The buildings opaque: the style's let the streets and their labels show through them (`fill-extrusion-opacity` 0.8)
city.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
tiles.labels();

/** What each button drapes: the roofs, every face, nothing */
const DRAPES: Record<string, Drape | undefined> = {
  roofs: { raster: ortho },
  all: { raster: ortho, faces: 'all' },
  none: undefined,
};

Object.entries(DRAPES).forEach(([name, drape]) => {
  element(name, HTMLButtonElement).addEventListener('click', () => {
    city.setDrape(drape);
    Object.keys(DRAPES).forEach((other) => {
      element(other).classList.toggle('on', other === name);
    });
  });
});
