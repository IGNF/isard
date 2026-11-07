/** A drone's video south of Cheyenne, Wyoming, and its KLV metadata (TypeScript, React, web component and React
 * Native): where they are served, the imagery under them, the view, the camera following the frame's center */
import type { KlvFrame, LonLat, RasterOptions } from 'isard';

/** Esri's sample video for Full Motion Video (ArcGIS Online), served from isard-data by jsDelivr: a drone at about
 * 2900 m following a truck on the Interstate 25 for 148 s, the video in H.264 (1280 × 720, 18 MB) and its KLV packets
 * (MISB ST 0601), five a second */
const DATA = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v5/drone';
export const VIDEO = `${DATA}/truck.mp4`;
export const KLV = `${DATA}/truck.klv`;

/** The USDA's aerial photography (NAIP, public domain) from the USGS National Map, 0.6 m a pixel: an image service's
 * `exportImage` for each tile's box */
export const IMAGERY: RasterOptions = {
  url:
    'https://imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPImagery/ImageServer/exportImage' +
    '?f=image&format=jpg&size=256,256&bboxSR=3857&imageSR=3857&bbox={bbox}',
  attribution: 'NAIP imagery: USDA, USGS The National Map',
  maxZoom: 19,
};

/** The highway where the video starts, from the drone's side: the view the map follows from */
export const CAMERA = { center: [-104.851, 41.1068] as LonLat, zoom: 18, pitch: 50, bearing: 55 };
/** The whole stretch of highway the video follows (3.8 km, north to south), from the south: where the map cannot follow
 * the video */
export const STRETCH = { center: [-104.8525, 41.0898] as LonLat, zoom: 14.6, pitch: 35, bearing: 0 };

/** Degrees clockwise from north from `a` to `b` */
const bearing = ([lon1, lat1]: LonLat, [lon2, lat2]: LonLat) => {
  const east = (lon2 - lon1) * Math.cos((((lat1 + lat2) / 2) * Math.PI) / 180);

  return (Math.atan2(east, lat2 - lat1) * 180) / Math.PI;
};

/** Where the map looks at `time` (seconds of the video): the frame's center, from the drone's side (as it looks at it),
 * between the two packets round that time */
export const chase = (frames: readonly KlvFrame[], time: number) => {
  const placed = frames.flatMap(({ time: at, sensor, frameCenter }) =>
    sensor.position && frameCenter
      ? [{ at, center: frameCenter.position, from: bearing(sensor.position, frameCenter.position) }]
      : [],
  );
  const next = placed.findIndex((p) => p.at > time);
  const a = placed[Math.max(0, (next < 0 ? placed.length : next) - 1)];
  const b = placed[next < 0 ? placed.length - 1 : next];

  if (!a || !b) return undefined;

  const f = b.at > a.at ? Math.min(1, Math.max(0, (time - a.at) / (b.at - a.at))) : 0;
  // The shorter way round
  const turn = ((((b.from - a.from) % 360) + 540) % 360) - 180;

  return {
    center: [a.center[0] + (b.center[0] - a.center[0]) * f, a.center[1] + (b.center[1] - a.center[1]) * f] as LonLat,
    bearing: a.from + turn * f,
  };
};
