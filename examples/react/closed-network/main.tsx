/**
 * A closed network in React: the map's requests kept on the network's servers (`setAllowedOrigins`, for the whole page,
 * before the map), PLAN IGN's style, sprite and fonts from a folder gathered by `isard assets` (`glyphs`, the
 * style's URL), its tiles from the Géoplateforme, a `<VectorTiles>` with its `<Geometry>` and `<Labels>`. A raster of
 * OpenStreetMap's tiles, off the network: its requests refused before they go out, counted in a state.
 */
import { setAllowedOrigins } from 'isard';
import { Geometry, IsardMap, Labels, Layer, VectorTiles } from 'isard/react';
import { useSyncExternalStore } from 'react';
import { createRoot } from 'react-dom/client';
import { ALLOWED, CAMERA, GLYPHS, OUTSIDE, refusedLine, STYLE } from '../../shared/closed-network.ts';
import { element } from '../../shared/page.ts';

/** The requests refused, by host, and who follows them */
const refused = new Map<string, number>();
const listeners = new Set<() => void>();
let line = refusedLine(refused);

setAllowedOrigins(ALLOWED, {
  onRefused: (url) => {
    const { host } = new URL(url);

    refused.set(host, (refused.get(host) ?? 0) + 1);
    line = refusedLine(refused);
    listeners.forEach((listener) => {
      listener();
    });
  },
});

const subscribe = (listener: () => void) => {
  listeners.add(listener);

  return () => listeners.delete(listener);
};

const App = () => {
  const refusals = useSyncExternalStore(subscribe, () => line);

  return (
    <>
      <IsardMap id="map" {...CAMERA} projection="mercator" basemap="none" glyphs={GLYPHS}>
        <VectorTiles style={STYLE}>
          <Geometry />
          <Labels />
        </VectorTiles>
        {/* Off the network: refused */}
        <Layer type="raster" url={OUTSIDE} opacity={0.5} />
      </IsardMap>
      <div className="panel">
        <h1>A closed network</h1>
        <p>
          The map's requests kept on the network's servers: PLAN IGN's style, sprite and fonts from a folder gathered by
          <code> isard assets</code>, its tiles from the Géoplateforme. OpenStreetMap's tiles, off the network, are
          refused before they go out.
        </p>
        <p>{refusals}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
