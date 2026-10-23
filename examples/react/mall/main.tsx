/**
 * Inside a shopping mall in React: Westfield Les 4 Temps at La Défense, its shops, corridors, walls and pillars as
 * OpenStreetMap maps them indoors, raised as geometry (`<Layer type="extrusions">`) over the city's vector map
 * (`<VectorGeometry>`), its shops named (`<Layer type="symbols">`). The floor shown is a state: the layers follow it
 * (their style and filter), the camera eases to the floors stacked and back. The features' style is the TypeScript
 * version's (`indoor.ts`).
 */
import { type FeatureCollection, OPENFREEMAP_STYLES, Popup, type StyleLayer } from 'isard';
import { IsardMap, Layer, type LayerHandles, useMap, useMapEvent, VectorGeometry } from 'isard/react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  CAMERAS,
  CATEGORIES,
  describeShop,
  FLOORS,
  type Floor,
  type Indoor,
  indoorColor,
  indoorStyle,
} from '../../mall/indoor.ts';
import { element } from '../../shared/page.ts';

// Outside the components: the same functions at each render
/** The city flat around the mall: its buildings would hide it */
const flat = (l: StyleLayer) => l.type !== 'fill-extrusion';
const name = (p: Indoor) => p.name ?? '';

/** The street names and places of the style, not its points of interest (the shops are the mall's) */
const StreetNames = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.positron });

    tiles.labels({ layers: (l) => !l.id.startsWith('poi') });

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

/** A click on a shop tells what it is */
const ShopPopup = ({ layer }: { layer: LayerHandles<Indoor>['extrusions'] | undefined }) => {
  const map = useMap();
  const [popup] = useState(() => new Popup());

  useEffect(
    () => () => {
      popup.remove();
    },
    [popup],
  );
  useMapEvent('click', ({ point, lonLat }) => {
    const hit = layer && map?.pickFeature(point, { layers: [layer] });
    const p = hit && layer?.featureAt(hit.index)?.properties;

    if (!map || !lonLat || (p?.kind !== 'room' && p?.kind !== 'partition')) {
      popup.remove();

      return;
    }
    popup.setLonLat(lonLat).setText(describeShop(p)).addTo(map);
  });

  return null;
};

/** The camera eased to the floors stacked, and back to a floor */
const Camera = ({ stacked }: { stacked: boolean }) => {
  const map = useMap();
  const first = useRef(true);

  useEffect(() => {
    if (first.current) {
      first.current = false;

      return;
    }
    map?.easeTo(stacked ? CAMERAS.all : CAMERAS.floor);
  }, [map, stacked]);

  return null;
};

const App = () => {
  const [data, setData] = useState<FeatureCollection<Indoor>>();
  const [floor, setFloor] = useState<Floor>(2);
  const [layer, setLayer] = useState<LayerHandles<Indoor>['extrusions']>();
  const style = useMemo(() => indoorStyle(floor), [floor]);
  const named = useMemo(
    () =>
      data && {
        type: 'FeatureCollection' as const,
        features: data.features.filter((f) => f.properties.kind === 'room' && f.properties.name),
      },
    [data],
  );

  // The mall's features, fetched once
  useEffect(() => {
    fetch('../../mall/les-4-temps.geojson')
      .then((r) => r.json())
      .then(setData);
  }, []);

  return (
    <>
      <IsardMap id="map" {...CAMERAS.floor} basemap="none">
        <VectorGeometry style={OPENFREEMAP_STYLES.positron} layers={flat} />
        {data && <Layer type="extrusions" data={data} color={indoorColor} {...style} onLayer={setLayer} />}
        {named && (
          <Layer
            type="symbols"
            data={named}
            text={name}
            size={11}
            color="#2b2f38"
            haloColor="#ffffff"
            haloWidth={1.5}
            maxWidth={7}
            filter={style.filter}
            visible={floor !== 'all'}
          />
        )}
        <StreetNames />
        <ShopPopup layer={layer} />
        <Camera stacked={floor === 'all'} />
      </IsardMap>
      <div className="panel">
        <h1>Inside a shopping mall</h1>
        <p>
          Westfield Les 4 Temps at La Défense, inside: its shops, corridors, walls and pillars as OpenStreetMap maps
          them, floor by floor, raised as geometry. Pick a floor, or see them all; click a shop.
        </p>
        <p className="floors">
          {[...FLOORS, 'all' as const].map((f) => (
            <button key={f} type="button" className={f === floor ? 'on' : ''} onClick={() => setFloor(f)}>
              {f === 'all' ? 'All floors' : `Level ${f}`}
            </button>
          ))}
        </p>
        <p className="legend">
          {Object.values(CATEGORIES)
            .slice(0, 5)
            .map(([label, color]) => (
              <span key={label}>
                <i style={{ background: color }} />
                {label}
              </span>
            ))}
        </p>
        <p className="credit">Indoor data © OpenStreetMap contributors (ODbL)</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
