/**
 * Tiles carried in an MBTiles file (#267): Briançon's area as PLAN IGN's images, the file read in place by range
 * requests (`map.addMbtiles`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { FILES } from '../../shared/mbtiles.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

await map.addMbtiles({ url: FILES.images });
