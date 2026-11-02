/**
 * OGC API - Tiles in React: two collections' tilesets read from their metadata, their Web Mercator one taken from each
 * list (`useLoaded`): a mosaic of images over Daraa (a map tileset) as a `<Layer type="raster">` (`ogcMapTiles`), under
 * its roads (a vector tileset) as the source of a MapLibre style (`ogcVectorSource`) drawn as geometry
 * (`<VectorTiles>`, `<Geometry>`). CubeWerx's demonstration, the OGC's testbed data.
 */
import { ogcMapTiles, ogcVectorSource, type Style } from 'isard';
import { Geometry, IsardMap, Layer, useLoaded, VectorTiles } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { MOSAIC_TILES, ROAD_TILES } from '../../shared/ogcapi.ts';
import { element } from '../../shared/page.ts';

const CREDIT = 'Daraa: OGC testbed data, CubeWerx';

/** The roads' style, its source read from the vector tileset */
const roadsStyle = async (signal: AbortSignal): Promise<Style> => ({
  version: 8,
  sources: { roads: await ogcVectorSource(ROAD_TILES, { signal }) },
  layers: [
    {
      id: 'roads',
      type: 'line',
      source: 'roads',
      'source-layer': 'TransportationGroundCrv',
      paint: { 'line-color': '#ffcc33', 'line-width': 2 },
    },
  ],
});

const App = () => {
  const mosaic = useLoaded('mosaic', (signal) => ogcMapTiles(MOSAIC_TILES, { attribution: CREDIT, signal }));
  const style = useLoaded('roads', roadsStyle);

  return (
    <>
      <IsardMap id="map" center={[36.105, 32.615]} zoom={14} basemap="none" projection="mercator">
        {mosaic && <Layer type="raster" {...mosaic} />}
        {style && (
          <VectorTiles style={style} attribution={CREDIT}>
            <Geometry />
          </VectorTiles>
        )}
      </IsardMap>
      <div className="panel">
        <h1>OGC API - Tiles</h1>
        <p>
          A mosaic of images from an OGC API - Tiles map tileset, under the roads from a vector tileset: each read from
          its tilesets' metadata, its Web Mercator one taken.
        </p>
        <p className="credit">Daraa, the OGC's testbed data, served by CubeWerx's demonstration.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
