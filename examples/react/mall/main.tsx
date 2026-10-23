/**
 * Inside a shopping mall in React: Westfield Les 4 Temps at La Défense, its five floors stacked as they stand, as
 * OpenStreetMap maps them indoors: shops, walls, corridors, escalators and stairs, lifts and facilities raised as
 * geometry (`<Layer type="extrusions">`) over the city's vector map (`<VectorGeometry>`), named at their floor
 * (`<Layer type="symbols" height>`). What shows (the floors, the walls, the names) is a state the layers' filters
 * follow. The features' style is the TypeScript version's (`indoor.ts`).
 */
import { type FeatureCollection, OPENFREEMAP_STYLES, Popup, type StyleLayer } from 'isard';
import { IsardMap, Layer, type LayerHandles, useMap, useMapEvent, VectorGeometry } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  CAMERA,
  CATEGORIES,
  describe,
  FLOORS,
  type Indoor,
  indoorBase,
  indoorColor,
  indoorFilter,
  indoorHeight,
  isNamed,
  nameFilter,
  nameHeight,
  nameText,
  type Shown,
  WAYS,
} from '../../mall/indoor.ts';
import { element } from '../../shared/page.ts';

// Outside the components: the same functions at each render
/** The city flat around the mall: its buildings would hide it */
const flat = (l: StyleLayer) => l.type !== 'fill-extrusion';
const nameSize = (p: Indoor) => (p.kind === 'room' ? 11 : 10);
const nameColor = (p: Indoor) => (p.kind === 'room' ? '#2b2f38' : indoorColor(p));
const LEGEND = [...Object.values(CATEGORIES).slice(0, 5), ...Object.values(WAYS)];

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

/** A click tells what is there: a shop, a way between floors, a facility */
const Describe = ({ layer }: { layer: LayerHandles<Indoor>['extrusions'] | undefined }) => {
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
    const text = p && describe(p);

    if (!map || !lonLat || !text) {
      popup.remove();

      return;
    }
    popup.setLonLat(lonLat).setText(text).addTo(map);
  });

  return null;
};

const App = () => {
  const [data, setData] = useState<FeatureCollection<Indoor>>();
  const [shown, setShown] = useState<Shown>({ hidden: new Set(), walls: true, names: true });
  const [layer, setLayer] = useState<LayerHandles<Indoor>['extrusions']>();
  const filter = useMemo(() => indoorFilter(shown), [shown]);
  const namesFilter = useMemo(() => nameFilter(shown), [shown]);
  const named = useMemo(
    () => data && { type: 'FeatureCollection' as const, features: data.features.filter((f) => isNamed(f.properties)) },
    [data],
  );
  /** A floor shown or hidden */
  const flip = (floor: number) =>
    setShown((s) => {
      const hidden = new Set(s.hidden);

      if (!hidden.delete(floor)) hidden.add(floor);

      return { ...s, hidden };
    });

  // The mall's features, fetched once
  useEffect(() => {
    fetch('../../mall/les-4-temps.geojson')
      .then((r) => r.json())
      .then(setData);
  }, []);

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="none">
        <VectorGeometry style={OPENFREEMAP_STYLES.positron} layers={flat} />
        {data && (
          <Layer
            type="extrusions"
            data={data}
            base={indoorBase}
            height={indoorHeight}
            color={indoorColor}
            filter={filter}
            onLayer={setLayer}
          />
        )}
        {named && (
          <Layer
            type="symbols"
            data={named}
            text={nameText}
            height={nameHeight}
            size={nameSize}
            color={nameColor}
            haloColor="#ffffff"
            haloWidth={1.5}
            maxWidth={7}
            filter={namesFilter}
          />
        )}
        <StreetNames />
        <Describe layer={layer} />
      </IsardMap>
      <div className="panel">
        <h1>Inside a shopping mall</h1>
        <p>
          Westfield Les 4 Temps at La Défense, its five floors stacked as they stand: the shops, their walls, the
          corridors, the escalators and stairs between the floors, the lifts, the toilets and the entrances, as
          OpenStreetMap maps them. Hide a floor, the walls or the names to look inside; click what you see.
        </p>
        <p className="floors">
          {FLOORS.map((floor) => (
            <button
              key={floor}
              type="button"
              className={shown.hidden.has(floor) ? '' : 'on'}
              onClick={() => flip(floor)}
            >
              Level {floor}
            </button>
          ))}
          <button
            type="button"
            className={shown.walls ? 'on' : ''}
            onClick={() => setShown((s) => ({ ...s, walls: !s.walls }))}
          >
            Walls
          </button>
          <button
            type="button"
            className={shown.names ? 'on' : ''}
            onClick={() => setShown((s) => ({ ...s, names: !s.names }))}
          >
            Names
          </button>
        </p>
        <p className="legend">
          {LEGEND.map(([label, color]) => (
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
