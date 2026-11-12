/**
 * Vector tiles in another grid in React (#252): the Moselle's vineyards from an OGC API - Tiles tileset in UTM zone
 * 32N (`ogcSource(url, { tileMatrixSet })`, `useLoaded`), redrawn as Web Mercator tiles by the map's workers
 * (`<VectorTiles>`, `<Geometry>`).
 */
import { ogcSource, type Style } from 'isard';
import { Geometry, IsardMap, useLoaded, VectorTiles } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { MOSEL, VINEYARD_CREDIT, VINEYARD_GRID, VINEYARD_TILESETS, vineyardStyle } from '../../shared/ogcapi.ts';
import { element } from '../../shared/page.ts';

/** The vineyards' style, its source read from the tileset in UTM zone 32N */
const style = async (signal: AbortSignal): Promise<Style> =>
  vineyardStyle(await ogcSource(VINEYARD_TILESETS, { tileMatrixSet: VINEYARD_GRID, signal }));

const App = () => {
  const vineyards = useLoaded('vineyards', style);

  return (
    <>
      <IsardMap id="map" {...MOSEL} basemap="osm-positron" projection="mercator">
        {vineyards && (
          <VectorTiles style={vineyards} attribution={VINEYARD_CREDIT}>
            <Geometry />
          </VectorTiles>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Vector tiles in another grid</h1>
        <p>
          The Moselle's vineyards from an OGC API - Tiles tileset in UTM zone 32N, its tiles redrawn as Web Mercator
          ones by the map's workers.
        </p>
        <p className="credit">
          Vineyards: Landwirtschaftskammer Rheinland-Pfalz, served by ldproxy's demonstration (interactive instruments).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
