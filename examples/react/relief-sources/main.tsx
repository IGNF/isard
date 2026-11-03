/**
 * A relief of several sources in React: the IGN's terrain model (RGE ALTI, France only) composed over the worldwide
 * Terrain Tiles, where the IGN's has no altitudes (Italy and Switzerland, beyond the Mont Blanc); then a pit dug within
 * a polygon (`mode: 'subtract'`). The map's `terrain` with `sources` lays each over those before it, the buttons
 * change it; the Sentinel-2 image draped over it follows the composed surface.
 */
import type { GeoMap } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { ATTRIBUTION, CAMERA, RELIEFS, SENTINEL } from '../../shared/relief-sources.ts';

const App = () => {
  const [shown, setShown] = useState(1);
  const map = useRef<GeoMap>(undefined);
  /** A relief, and its view */
  const show = (i: number) => {
    setShown(i);

    const camera = RELIEFS[i]?.camera;

    if (camera) map.current?.flyTo(camera, { duration: 2500 });
  };

  return (
    <>
      <IsardMap
        id="map"
        ref={map}
        {...CAMERA}
        basemap="osm-positron"
        terrain={RELIEFS[shown]?.terrain ?? true}
        projection="mercator"
      >
        <Layer type="raster" url={SENTINEL} attribution={ATTRIBUTION} />
      </IsardMap>
      <div className="panel">
        <h1>A relief of several sources</h1>
        <p>
          The IGN's terrain model, France only, composed over the worldwide Terrain Tiles beyond the border at the Mont
          Blanc; then a pit dug within a polygon.
        </p>
        <p className="buttons">
          {RELIEFS.map(({ name }, i) => (
            <button key={name} type="button" className={i === shown ? 'on' : undefined} onClick={() => show(i)}>
              {name}
            </button>
          ))}
        </p>
        <p className="credit">IGN RGE ALTI; Terrain Tiles (Mapzen, AWS); Copernicus Sentinel-2 (ESA).</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
