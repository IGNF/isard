/**
 * The globe in React: the IGN orthophotos (Géoplateforme; worldwide imagery at low zoom) on a sphere among the stars,
 * turning slowly until the map is touched; a click flies to the point (van Wijk and Nuij's path, as MapLibre's flyTo),
 * the sphere blending into Web Mercator on the way. The arrows go to the Moon and Mars: the body is set when a map is
 * created, so each is a new map in the same element (a new `key`).
 */
import { IsardMap, type IsardMapProps, Layer, useFrame, useMap, useMapEvent } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { BODIES, cameraOf, EARTH, flightZoom } from '../../shared/globe.ts';
import { element } from '../../shared/page.ts';

/** Turns the map around a few degrees a second while `turning`; a click flies to the point (and stops the turn) */
const Spin = ({ zoom, turning, onStop }: { zoom: number; turning: boolean; onStop: () => void }) => {
  const map = useMap();
  const last = useRef<number>(undefined);

  // The slow turn of the globe, each frame
  useFrame((now) => {
    if (map && turning && last.current !== undefined) {
      const { center } = map.getCamera();

      map.setCamera({ center: [center[0] + ((now - last.current) / 1000) * 4, center[1]] });
    }
    last.current = now;
  });
  useMapEvent('click', ({ lonLat }) => {
    onStop();
    if (lonLat) map?.flyTo({ center: lonLat, zoom, pitch: 45 }, { duration: 5000 });
  });

  return null;
};

const App = () => {
  const [index, setIndex] = useState(0);
  // Turning until the first press on the map; again on another body
  const [turning, setTurning] = useState(true);
  const shownBody = BODIES[index] ?? EARTH;
  const { body, name, text, mosaic } = shownBody;
  const earth = body === 'earth';
  // The Earth has its basemap; the other bodies their mosaic
  const basemap: Partial<IsardMapProps> = earth ? { basemap: 'ign-ortho' } : {};
  const step = (by: number) => {
    setIndex((i) => (i + by + BODIES.length) % BODIES.length);
    setTurning(true);
  };

  return (
    <>
      {/* A press anywhere on the map stops the turn (the wrapper adds no box: `display: contents`) */}
      <div style={{ display: 'contents' }} onPointerDown={() => setTurning(false)}>
        <IsardMap key={name} id="map" body={body} {...cameraOf(shownBody)} projection="globe" {...basemap}>
          {mosaic && <Layer type="raster" {...mosaic} grid="equirectangular" />}
          <Spin zoom={flightZoom(shownBody)} turning={turning} onStop={() => setTurning(false)} />
        </IsardMap>
      </div>
      <div className="panel">
        <h1>{name}</h1>
        <p>{text}</p>
        <p>The arrows go to the Earth, the Moon and Mars.</p>
      </div>
      <button type="button" className="arrow" id="previous" aria-label="Previous body" onClick={() => step(-1)}>
        ‹
      </button>
      <button type="button" className="arrow" id="next" aria-label="Next body" onClick={() => step(1)}>
        ›
      </button>
    </>
  );
};

createRoot(element('root')).render(<App />);
