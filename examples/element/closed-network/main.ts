/**
 * A closed network: the map's requests kept on the network's servers (`setAllowedOrigins`, for the whole page, before
 * the map), PLAN IGN's style, sprite and fonts from a folder gathered by `npx isard-assets` (`glyphs`, the style's URL),
 * its tiles from the Géoplateforme. A raster of OpenStreetMap's tiles, off the network: its requests refused before
 * they go out and reported (`onRefused`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others `options`
 * set before, the map awaited from it (`ready`).
 */

import { setAllowedOrigins } from 'isard';
import { defineIsardMap } from 'isard/element';
import { ALLOWED, GLYPHS, OUTSIDE, refusedLine, STYLE } from '../../shared/closed-network.ts';
import { element, mapElement } from '../../shared/page.ts';

/** The requests refused, by host */
const refused = new Map<string, number>();

setAllowedOrigins(ALLOWED, {
  onRefused: (url) => {
    const { host } = new URL(url);

    refused.set(host, (refused.get(host) ?? 0) + 1);
    element('refused').textContent = refusedLine(refused);
  },
});

const view = mapElement();

view.options = { glyphs: GLYPHS };
defineIsardMap();

const map = await view.ready;
const plan = map.vectorTiles({ style: STYLE });

plan.raster();
plan.labels();
// Off the network: refused
map.addRaster({ url: OUTSIDE, opacity: 0.5 });
