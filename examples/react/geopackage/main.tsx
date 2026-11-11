/**
 * A GeoPackage in React (#267): Briançon carried in one SQLite file read in place, its tile table drawn as a raster
 * layer reprojected from its Lambert-93 grid (`map.addGeoPackage`, from `useMap`), its forts read as GeoJSON
 * (`openGeoPackage(url).features`) into feature `<Layer>`s.
 */
import { type FeatureCollection, openGeoPackage, type Properties, type RasterLayer } from 'isard';
import { IsardMap, Layer, useMap } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, DISC, FILL, FORTS, GPKG, IGN, LABEL, OUTLINE } from '../../shared/geopackage.ts';
import { element } from '../../shared/page.ts';

/** Layers taken off the map */
const remove = (layers: RasterLayer[]) => {
  layers.forEach((layer) => {
    layer.remove();
  });
};

/** The file's tile tables on the map while mounted */
const Tiles = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return undefined;

    const added: { layers: RasterLayer[]; gone?: boolean } = { layers: [] };

    void map.addGeoPackage({ url: GPKG, attribution: IGN }).then((layers) => {
      added.layers = layers;
      if (added.gone) remove(layers);
    });

    return () => {
      added.gone = true;
      remove(added.layers);
    };
  }, [map]);

  return null;
};

const name = (p: Properties) => String(p.name ?? '');

const App = () => {
  const [forts, setForts] = useState<FeatureCollection>();

  useEffect(() => {
    void openGeoPackage(GPKG).features(FORTS).then(setForts);
  }, []);

  const polygons = forts?.features.filter((f) => f.geometry?.type === 'Polygon') ?? [];
  const points = forts?.features.filter((f) => f.geometry?.type === 'Point') ?? [];

  return (
    <>
      <IsardMap id="map" {...CAMERA} projection="mercator">
        <Tiles />
        {forts && (
          <>
            <Layer type="fills" data={polygons} {...FILL} order={1} />
            <Layer type="lines" data={polygons} {...OUTLINE} order={1} />
            <Layer type="circles" data={points} {...DISC} order={1} />
            <Layer type="symbols" data={forts} text={name} {...LABEL} order={1} />
          </>
        )}
      </IsardMap>
      <div className="panel">
        <h1>A GeoPackage</h1>
        <p>
          Briançon in one GeoPackage file read in place: PLAN IGN in its Lambert-93 tile grid, reprojected; the forts,
          features in Lambert-93 (their positions approximate).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
