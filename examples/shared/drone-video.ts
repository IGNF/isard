/** A drone's infrared video over Cold Lake, Alberta, and its KLV metadata (TypeScript, React, web component and React
 * Native): where they are served, the imagery under them, the view */
import type { RasterOptions } from 'isard';

/** An extract of the MISB's sample "Night Flight IR" (samples.ffmpeg.org), served from isard-data by jsDelivr: 100 s
 * of the approach to a building and the flight over it, the video in H.264 (6 MB) and its KLV packets (MISB ST 0601)
 * from the extract's first */
const DATA = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v3/drone';
export const VIDEO = `${DATA}/night-flight-ir.mp4`;
export const KLV = `${DATA}/night-flight-ir.klv`;

/** EOX's Sentinel-2 cloudless of 2016 (CC BY 4.0), 10 m a pixel */
export const IMAGERY: RasterOptions = {
  url: 'https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg',
  attribution: 'Sentinel-2 cloudless by EOX IT Services GmbH (contains modified Copernicus Sentinel data 2016)',
};

/** The building the sensor follows, from the south-east as the drone comes */
export const CAMERA = { center: [-110.0565, 54.7899] as [number, number], zoom: 16, pitch: 55, bearing: 322 };
