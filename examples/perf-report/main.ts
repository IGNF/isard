/**
 * The performance report of a map (`map.report()`): the Lille photomesh over the IGN orthophoto, turning slowly, a
 * report recorded every few seconds (its frames, the GPU's time by layer, the requests by server, the causes of
 * slowness with what to do), shown in the panel and copied as JSON for an issue.
 */
import { GeoMap, type MapReport } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, PHOTOMESH, SECONDS, showReport, TURN_MS } from '../shared/perf-report.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' });

map.addTiles3d({ url: PHOTOMESH, maxScreenSpaceError: 8 });

/** A turn at an even speed from where the camera is */
const turn = () => map.easeTo({ bearing: map.getCamera().bearing + 360 }, { duration: TURN_MS, easing: (t) => t });

let last: MapReport | undefined;

element('copy').addEventListener('click', () => {
  if (last) void navigator.clipboard.writeText(JSON.stringify(last, null, 2));
});

for (;;) {
  turn();
  last = await map.report({ seconds: SECONDS });
  showReport(element('report'), last);
}
