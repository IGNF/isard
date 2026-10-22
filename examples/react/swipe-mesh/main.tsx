/**
 * Swipe on a textured mesh in React: the photomeshes of the Eurométropole de Strasbourg (open data, 3D Tiles) of 2018
 * and of 2022 around the cathedral, alone (no relief nor imagery), either side of a line. The 2018 mesh is in the `<Swipe>`, shown
 * left of the line only; the 2022 one in its `<SwipeOther>`, shown right of it only: two meshes of the same place,
 * never drawn over each other. The line drags, its position a state.
 */
import type { GeoMap } from 'isard';
import { IsardMap, Layer, Swipe, SwipeOther } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const PHOTOMESHES = 'https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT';

const App = () => {
  const map = useRef<GeoMap>(undefined);
  // CSS pixels from the left of the map, once it is there
  const [position, setPosition] = useState<number>();
  const place = (x: number) => setPosition(Math.max(0, Math.min(map.current?.getContainer().clientWidth ?? 0, x)));

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        center={[7.7505, 48.5817]}
        zoom={17}
        pitch={60}
        bearing={70}
        // The meshes alone: no relief nor imagery under them (at their ground's height, they would show through); the
        // camera settles on the meshes
        basemap="none"
        // 3D Tiles at once: the engine that draws them from the start, not after the one without them
        tiles3d
        onLoad={(created) => setPosition(created.getContainer().clientWidth / 2)}
        onResize={({ width }) => setPosition((x) => Math.min(width, x ?? width / 2))}
      >
        {position !== undefined && (
          <Swipe position={position}>
            {/* ContextCapture's 2018 mesh: its geometric errors call for a lower threshold, for the same detail */}
            <Layer type="tiles3d" url={`${PHOTOMESHES}/EMS_PM2018_Upgraded/tileset.json`} maxScreenSpaceError={4} />
            <SwipeOther>
              <Layer type="tiles3d" url={`${PHOTOMESHES}/EMS_PM2022/tileset.json`} maxScreenSpaceError={16} />
            </SwipeOther>
          </Swipe>
        )}
      </IsardMap>
      {position !== undefined && (
        <div
          id="line"
          style={{ left: `${position}px` }}
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            e.preventDefault();
          }}
          onPointerMove={(e) => {
            if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
            place(e.clientX - (map.current?.getContainer().getBoundingClientRect().left ?? 0));
          }}
        />
      )}
      <div className="panel">
        <h1>Swipe on a mesh</h1>
        <p>
          Strasbourg around the cathedral in 3D: left of the line, the photomesh of 2018; right of it, the one of 2022.
          Drag the line, turn the map.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
