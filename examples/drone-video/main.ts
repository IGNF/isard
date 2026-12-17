/**
 * A drone's video: a video thrown onto the ground from the camera each frame was taken from, as its KLV metadata
 * says (MISB ST 0601: the platform's place and attitude, the sensor's angles and fields of view, the frame's center),
 * `addVideo` with `klv`, the camera following the video's time. Esri's sample video for Full Motion Video: a drone
 * following a truck on the Interstate 25 south of Cheyenne (Wyoming), over the NAIP's aerial photography and the
 * Terrain Tiles' relief; the map following the frame's center from the drone's side (`chase`, the packets read by the
 * video: `video.getPackets()`), the video shown in the panel too.
 */
import { GeoMap, type KlvFrame } from 'isard';
import { CAMERA, chase, IMAGERY, KLV, VIDEO } from '../shared/drone-video.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, terrain: {}, projection: 'mercator' });

map.addRaster(IMAGERY);
const video = map.addVideo({ video: VIDEO, klv: KLV });
const follow = element('follow');

element('frame').append(video.element);

// The packets, asked of the engine until it has read them, then kept
let packets: readonly KlvFrame[] | undefined;

// Each frame of the page, while following: the map on the frame's center, as the drone looks at it
const track = () => {
  packets ??= video.getPackets();

  const view = follow instanceof HTMLInputElement && follow.checked && chase(packets ?? [], video.element.currentTime);

  if (view) map.setCamera(view);
  requestAnimationFrame(track);
};

track();
