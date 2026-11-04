/**
 * The performance report of a map (`map.report()`): the Lille photomesh over the IGN orthophoto, turning slowly, a
 * report recorded every few seconds, shown in the panel and copied as JSON for an issue.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import type { MapReport } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { PHOTOMESH, SECONDS, showReport, TURN_MS } from '../../shared/perf-report.ts';

defineIsardMap();

const map = await mapElement().ready;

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
