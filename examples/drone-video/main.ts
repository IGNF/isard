/**
 * A drone's video: an infrared video thrown onto the ground from the camera each frame was taken from, as its KLV
 * metadata says (MISB ST 0601: the platform's place and attitude, the sensor's angles and fields of view, the frame's
 * center), `addVideo` with `klv`, the camera following the video's time. An extract of the MISB's sample "Night Flight
 * IR": the approach to a building near Cold Lake (Alberta) and the flight over it, over Sentinel-2's imagery and the
 * Terrain Tiles' relief; the video shown in the panel too.
 */
import { GeoMap } from 'isard';
import { CAMERA, IMAGERY, KLV, VIDEO } from '../shared/drone-video.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, terrain: {}, projection: 'mercator' });

map.addRaster(IMAGERY);
element('frame').append(map.addVideo({ video: VIDEO, klv: KLV }).element);
