/**
 * A Potree point cloud: iTowns' sample lion, a Potree 2.0 octree (`metadata.json`, `hierarchy.bin`, `octree.bin`, its
 * nodes compressed by Brotli, 4 million points), read by ranges as a COPC file is and decoded in the workers. Not
 * georeferenced: its metres stood in the Tuileries by a Transverse Mercator of its own (`crs`).
 */
import { GeoMap, transverseMercator } from 'isard';
import { element } from '../shared/page.ts';
import { LION_FRAME, LION_OFFSET, POTREE_CAMERA, POTREE_URL } from '../shared/potree.ts';

const map = await GeoMap.create(element('map'), { ...POTREE_CAMERA, projection: 'mercator' });

map.addPointCloud({
  url: POTREE_URL,
  crs: transverseMercator(LION_FRAME),
  geoid: false,
  verticalOffset: LION_OFFSET,
  colorBy: 'rgb',
});
