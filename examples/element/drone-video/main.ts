/**
 * A drone's video: an infrared video thrown onto the ground from the camera each frame was taken from, as its KLV
 * metadata says (MISB ST 0601), `addVideo` with `klv`, the camera following the video's time; over Sentinel-2's
 * imagery and the Terrain Tiles' relief, the video shown in the panel too.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { IMAGERY, KLV, VIDEO } from '../../shared/drone-video.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.setTerrain({});
map.addRaster(IMAGERY);
element('frame').append(map.addVideo({ video: VIDEO, klv: KLV }).element);
