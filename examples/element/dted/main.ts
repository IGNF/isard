/**
 * Elevations from DTED (#267): the relief of the Mont Blanc read from a DTED level 1 cell, composed over the worldwide
 * Terrain Tiles.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the relief (an object)
 * set once the map is there (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { LABEL, SUMMIT, TERRAIN } from '../../shared/dted.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.setTerrain(TERRAIN);
map.addSymbols({ data: SUMMIT, text: (p) => p.name, ...LABEL });
