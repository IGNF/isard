/**
 * Paris by night: the 3D vector map of OpenFreeMap's Liberty style (`vectors()`, `trees()`, `labels()`) once the sun
 * has set (`setSun` with a date of the night): the scene in the blue of the night, the windows of the buildings lit
 * floor by floor, the streets glowing, the labels over them. The night falls by itself as the sun sets, or `night`
 * sets it by hand.
 */
import { GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.3322, 48.8705],
  zoom: 16.4,
  pitch: 70,
  bearing: -20,
  basemap: 'none',
  // The 21st of June, 23:30 in Paris
  sun: { date: new Date('2026-06-21T21:30:00Z') },
});
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors();
tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
tiles.labels();
