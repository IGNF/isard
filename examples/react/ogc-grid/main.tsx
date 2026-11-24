/**
 * Vector tiles in another grid in React (#252): Cologne's land use from North Rhine-Westphalia's cadastre, an OGC API -
 * Tiles tileset in UTM zone 32N (`ogcSource(url, { tileMatrixSet })`, `useLoaded`), redrawn as Web Mercator tiles by
 * the map's workers (`<VectorTiles>`, `<Geometry>`).
 */
import { ogcSource, type Style } from 'isard';
import { Geometry, IsardMap, useLoaded, VectorTiles } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { COLOGNE, LAND_USE_GRID, LAND_USE_TILESETS, landUseStyle, NRW_CREDIT } from '../../shared/ogcapi.ts';
import { element } from '../../shared/page.ts';

/** The land use's style, its source read from the tileset in UTM zone 32N */
const style = async (signal: AbortSignal): Promise<Style> =>
  landUseStyle(await ogcSource(LAND_USE_TILESETS, { tileMatrixSet: LAND_USE_GRID, signal }));

const App = () => {
  const landUse = useLoaded('land-use', style);

  return (
    <>
      <IsardMap id="map" {...COLOGNE} basemap="osm-positron" projection="mercator">
        {landUse && (
          <VectorTiles style={landUse} attribution={NRW_CREDIT}>
            <Geometry />
          </VectorTiles>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Vector tiles in another grid</h1>
        <p>
          Cologne's land use from North Rhine-Westphalia's cadastre, an OGC API - Tiles tileset in UTM zone 32N, its
          tiles redrawn as Web Mercator ones by the map's workers.
        </p>
        <p className="credit">
          Cadastre: Geobasis NRW, Bezirksregierung Köln (dl-de/zero-2-0), served as OGC APIs by the Land.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
