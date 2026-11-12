/**
 * A Potree point cloud: iTowns' sample lion (Potree 2.0, Brotli), read by ranges and decoded in the workers, stood in
 * the Tuileries by a Transverse Mercator of its own (`crs`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { transverseMercator } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';
import { LION_FRAME, LION_OFFSET, POTREE_URL } from '../../shared/potree.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addPointCloud({
  url: POTREE_URL,
  crs: transverseMercator(LION_FRAME),
  geoid: false,
  verticalOffset: LION_OFFSET,
  colorBy: 'rgb',
});
