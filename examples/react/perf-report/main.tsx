/**
 * The performance report of a map in React (`map.report()`, the map from `onLoad`): the Lille photomesh over the IGN
 * orthophoto, turning slowly, a report recorded every few seconds, shown in the panel and copied as JSON for an issue.
 */
import type { GeoMap, MapReport } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, PHOTOMESH, reportLines, SECONDS, TURN_MS } from '../../shared/perf-report.ts';

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [report, setReport] = useState<MapReport>();

  // Reports one after the other while the camera turns, until the map goes
  useEffect(() => {
    if (!map) return;

    let live = true;
    const run = async () => {
      while (live) {
        map.easeTo({ bearing: map.getCamera().bearing + 360 }, { duration: TURN_MS, easing: (t) => t });

        const recorded = await map.report({ seconds: SECONDS });

        if (live) setReport(recorded);
      }
    };

    void run();

    return () => {
      live = false;
    };
  }, [map]);

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="ign-ortho" projection="mercator" onLoad={setMap}>
        <Layer type="tiles3d" url={PHOTOMESH} maxScreenSpaceError={8} />
      </IsardMap>
      <div className="panel">
        <h1>Performance report</h1>
        <p>
          Where the map spends its time, measured as it turns: its frames, the GPU by layer, the servers, and the causes
          of slowness with what to do.
        </p>
        {report ? (
          reportLines(report).map(({ title, lines }) => (
            <p key={title}>
              <strong>{title}</strong>
              {lines.map((line) => (
                <span key={line}>
                  <br />
                  {line}
                </span>
              ))}
            </p>
          ))
        ) : (
          <p>Recording…</p>
        )}
        <div className="buttons">
          <button
            type="button"
            onClick={() => {
              if (report) void navigator.clipboard.writeText(JSON.stringify(report, null, 2));
            }}
          >
            Copy as JSON
          </button>
        </div>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
