/**
 * A closed network: the map's requests kept on the network's servers (`setAllowedOrigins`, for the whole page, before
 * the map), PLAN IGN's style, sprite and fonts from a folder gathered by `npx isard-assets` (`glyphs`, the style's URL),
 * its tiles from the Géoplateforme. A raster of OpenStreetMap's tiles, off the network, is asked for: its requests are
 * refused before they go out and reported (`onRefused`), the map drawn without them.
 */
import { GeoMap, setAllowedOrigins } from 'isard';
import { ALLOWED, CAMERA, GLYPHS, OUTSIDE, refusedLine, STYLE } from '../shared/closed-network.ts';
import { element } from '../shared/page.ts';

/** The requests refused, by host */
const refused = new Map<string, number>();

setAllowedOrigins(ALLOWED, {
  onRefused: (url) => {
    const { host } = new URL(url);

    refused.set(host, (refused.get(host) ?? 0) + 1);
    element('refused').textContent = refusedLine(refused);
  },
});

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: 'mercator', basemap: 'none', glyphs: GLYPHS });
const plan = map.vectorTiles({ style: STYLE });

plan.raster();
plan.labels();
// Off the network: refused
map.addRaster({ url: OUTSIDE, opacity: 0.5 });
