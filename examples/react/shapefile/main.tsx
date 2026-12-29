/**
 * A Shapefile in React: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93
 * (`shapefile(url)`, read by the layers, reprojected from its `.prj`), as fills colored by their population through a ramp, their outlines
 * and their names. A Shapefile dropped on the map, or opened, is added the same way, the view fitted to it.
 */
import { type Feature, type FeatureFile, type GeoMap, IGN_ATTRIBUTION } from 'isard';
import { IsardMap, Layer, shapefile, useSource } from 'isard/react';
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { boundsOf, CAMERA, type Commune, RAMP, shapefilesOf } from '../../shared/shapefile.ts';

// The communes are the IGN's data
const ATTRIBUTION = { customAttribution: IGN_ATTRIBUTION };
const OUTLINE: [number, number][] = [
  [9, 0.5],
  [14, 2],
];
const LABEL_SIZE: [number, number][] = [
  [10, 10],
  [14, 14],
];
const label = (p: Commune) => p.nom_offici;

const App = () => {
  const communes = useSource(shapefile('../../shapefile/communes-lyon.zip'));
  // The communes' features, once the fills have read the file: the values and the names come from them
  const [features, setFeatures] = useState<Feature<Commune>[]>();
  // One value per feature, colored by the ramp: one texture upload
  const populations = useMemo(
    () => (features ? Float32Array.from(features, (f) => f.properties.population) : undefined),
    [features],
  );
  const map = useRef<GeoMap>(undefined);
  const [added, setAdded] = useState<FeatureFile[]>([]);
  const [status, setStatus] = useState('');
  const add = useCallback((files: Iterable<File>): void => {
    shapefilesOf(files).forEach(async (read) => {
      try {
        const data = await read;

        setAdded((all) => [...all, data]);
      } catch (error) {
        setStatus(error instanceof Error ? error.message : String(error));
      }
    });
  }, []);

  // Files dropped anywhere on the page
  useEffect(() => {
    const over = (event: DragEvent) => event.preventDefault();
    const drop = (event: DragEvent) => {
      event.preventDefault();
      add(event.dataTransfer?.files ?? []);
    };

    window.addEventListener('dragover', over);
    window.addEventListener('drop', drop);

    return () => {
      window.removeEventListener('dragover', over);
      window.removeEventListener('drop', drop);
    };
  }, [add]);

  return (
    <>
      <IsardMap ref={map} id="map" {...CAMERA} projection="mercator" attributionControl={ATTRIBUTION}>
        {communes && (
          <>
            <Layer
              type="fills"
              data={communes}
              color="#999"
              opacity={0.6}
              ramp={RAMP}
              {...(populations ? { values: populations } : {})}
              onLayer={(layer) =>
                void layer.whenLoaded().then(() => setFeatures(layer.features() as Feature<Commune>[]))
              }
            />
            <Layer type="lines" data={communes} color="#fff" width={OUTLINE} />
            {features && (
              <Layer
                type="symbols"
                data={features}
                text={label}
                size={LABEL_SIZE}
                color="#1d2433"
                haloColor="#fff"
                haloWidth={1.5}
                minZoom={10.5}
              />
            )}
          </>
        )}
        {added.map((data, k) => (
          // Added one after the other, never reordered
          // biome-ignore lint/suspicious/noArrayIndexKey: their order is their identity
          <Fragment key={k}>
            <Layer
              type="fills"
              data={data}
              color="#2f7fc4"
              opacity={0.35}
              onLayer={(layer) =>
                void layer.whenLoaded().then(
                  () => {
                    const bounds = boundsOf(layer.features());

                    if (bounds) map.current?.fitBounds(bounds, { padding: 40 });
                    setStatus(`${layer.features().length} features added`);
                  },
                  (error: unknown) => setStatus(error instanceof Error ? error.message : String(error)),
                )
              }
            />
            <Layer type="lines" data={data} color="#174f80" width={1.5} />
          </Fragment>
        ))}
      </IsardMap>
      <div className="panel">
        <h1>A Shapefile</h1>
        <p>
          The communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93, colored by their
          population. Drop your own on the map, or open it.
        </p>
        <p>
          <input
            type="file"
            accept=".zip,.shp,.dbf,.prj,.cpg,.shx"
            multiple
            aria-label="Open a Shapefile"
            onChange={(e) => add(e.currentTarget.files ?? [])}
          />
        </p>
        <p>{status}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
