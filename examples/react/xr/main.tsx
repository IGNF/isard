/**
 * Immersive views (WebXR) in React: the 3D vector map of Paris in a headset (`map.enterXR('immersive-vr')`) or laid on
 * a table (`'immersive-ar'`), through the WebGL2 fallback (`renderer="webgl2"`); each button where the browser offers
 * its mode (`GeoMap.xrSupported`).
 */
import { GeoMap, type MapXRSession, OPENFREEMAP_STYLES } from 'isard';
import { IsardMap } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, SESSIONS, toggle } from '../../shared/xr.ts';

/** The city as geometry, its buildings raised, roofed and opaque */
const build = (map: GeoMap) => {
  const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

  tiles.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
  tiles.trees();
  tiles.labels();
};

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [offered, setOffered] = useState<typeof SESSIONS>([]);
  const [labels, setLabels] = useState<Record<string, string>>({});
  const running = useRef<{ session?: MapXRSession | undefined }>({});

  useEffect(() => {
    void Promise.all(SESSIONS.map((s) => GeoMap.xrSupported(s.mode))).then((supported) =>
      setOffered(SESSIONS.filter((_, i) => supported[i])),
    );
  }, []);

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        projection="mercator"
        basemap="none"
        renderer="webgl2"
        onLoad={(m) => {
          build(m);
          setMap(m);
        }}
      />
      <div className="panel">
        <h1>Immersive views</h1>
        <p>Paris in 3D in a headset, or laid on a table at 1:2000. The buttons show where the browser offers WebXR.</p>
        <p>
          {offered.length === 0 && 'This browser offers no immersive session.'}
          {offered.map((session) => (
            <button
              key={session.mode}
              type="button"
              disabled={!map}
              onClick={() => {
                if (!map) return;
                toggle(map, session, running.current, (text) =>
                  setLabels((l) => ({ ...l, [session.mode]: text })),
                ).catch((error: unknown) => console.error(error));
              }}
            >
              {labels[session.mode] ?? session.label}
            </button>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
