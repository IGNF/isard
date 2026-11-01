/**
 * Viewshed in a React Native app: what can be seen from points. From the forecourt of the Sacré-Cœur on the hill of
 * Montmartre, over the IGN's relief (RGE ALTI) and the BD TOPO buildings raised to their height (read by the app from
 * the Géoplateforme's WFS), through isard's API from the app (the view's `api`): the scene is drawn from each observer
 * into a depth cube, and each pixel on screen tinted by whether something stands between it and every observer that
 * reaches it. A tap on the map adds an observer; its pin drags. On a building, the observer stands on its roof (found
 * in the app, in the buildings' outlines).
 */
import type { LonLat } from 'isard';
import { IsardMapView, type IsardMapViewHandle, type IsardObject, type MapLayer, prop } from 'isard-react-native';
import { useMemo, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.3435, 48.8848],
  zoom: 15.6,
  pitch: 55,
  bearing: 160,
  basemap: 'ign-plan-grey-vector',
  terrain: { model: 'ign' },
  projection: 'mercator',
};

/** The BD TOPO's buildings around the hill (west, south, east, north), at most 5,000, from the Géoplateforme's WFS
 * (2.0 in EPSG:4326: the box latitude first) */
const [WEST, SOUTH, EAST, NORTH] = [2.332, 48.877, 2.356, 48.893];
const BUILDINGS = `https://data.geopf.fr/wfs/ows?${new URLSearchParams({
  SERVICE: 'WFS',
  VERSION: '2.0.0',
  REQUEST: 'GetFeature',
  TYPENAMES: 'BDTOPO_V3:batiment',
  OUTPUTFORMAT: 'application/json',
  SRSNAME: 'EPSG:4326',
  BBOX: `${SOUTH},${WEST},${NORTH},${EAST},urn:ogc:def:crs:EPSG::4326`,
  COUNT: '5000',
})}`;

/** A new observer's settings: 1 m above what it stands on, looking one way as a camera */
const DEFAULTS = { height: 1, range: 900, direction: 170, tilt: 0, fov: 60, verticalFov: 120, opacity: 0.7 };

/** An observer: its pin, where it stands, the metres of the roof under it, its settings */
type Observer = typeof DEFAULTS & { pin: IsardObject; position: LonLat; base: number };

/** A building's outline (its rings, the outer one first) and its roof's height */
interface Footprint {
  rings: LonLat[][];
  roof: number;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isLonLat = (value: unknown): value is LonLat =>
  Array.isArray(value) && typeof value[0] === 'number' && typeof value[1] === 'number';

const isRing = (value: unknown): value is LonLat[] => Array.isArray(value) && value.every(isLonLat);

const isPolygon = (value: unknown): value is LonLat[][] => Array.isArray(value) && value.every(isRing);

/** The polygons of a geometry: one, several, none */
const polygonsOf = (geometry: unknown): LonLat[][][] => {
  if (!isRecord(geometry) || !Array.isArray(geometry.coordinates)) return [];
  if (geometry.type === 'Polygon') return isPolygon(geometry.coordinates) ? [geometry.coordinates] : [];
  if (geometry.type === 'MultiPolygon') return geometry.coordinates.filter(isPolygon);

  return [];
};

/** The buildings' outlines, each with its roof: its height where the BD TOPO gives it, else 6 m */
const footprintsOf = (data: unknown): Footprint[] =>
  isRecord(data) && Array.isArray(data.features)
    ? data.features.flatMap((feature: unknown) => {
        if (!isRecord(feature)) return [];

        const height = isRecord(feature.properties) ? feature.properties.hauteur : undefined;
        const roof = typeof height === 'number' ? height : 6;

        return polygonsOf(feature.geometry).map((rings) => ({ rings, roof }));
      })
    : [];

/** Whether a point is within a ring (a ray cast to the east crossing its edges an odd number of times) */
const inside = ([x, y]: LonLat, ring: LonLat[]) =>
  ring.reduce((within, [xi, yi], i) => {
    const [xj, yj] = ring.at(i - 1) ?? [xi, yi];

    return yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi ? !within : within;
  }, false);

/** Metres of the roof under a point, 0 off the buildings */
const roofAt = (footprints: readonly Footprint[], at: LonLat) =>
  footprints.find(({ rings: [outer = [], ...holes] }) => inside(at, outer) && !holes.some((h) => inside(at, h)))
    ?.roof ?? 0;

/** The observers to the map, each pin raised to the eye on what it stands on */
const show = (view: IsardMapViewHandle, observers: readonly Observer[]) => {
  observers.forEach((o) => {
    o.pin.setHeight(o.base + o.height, o.base);
  });
  view.api.setViewshed(observers.map(({ pin: _pin, base, ...o }) => ({ ...o, height: base + o.height })));
};

/** An observer at a place, on the roof there if any (the buildings' outlines as read so far), its pin dragged over
 * the map */
const add = (
  view: IsardMapViewHandle,
  observers: Observer[],
  footprints: { readonly current: readonly Footprint[] },
  lonLat: LonLat,
) => {
  const pin = view.make('Marker', { draggable: true }).setLonLat(lonLat).addTo(view.api);
  const observer: Observer = { pin, position: lonLat, base: roofAt(footprints.current, lonLat), ...DEFAULTS };

  observers.push(observer);
  // A pin dropped elsewhere: on the roof there, if any
  pin.on('dragend', (event: unknown) => {
    if (!isRecord(event) || !isLonLat(event.lonLat)) return;
    observer.position = event.lonLat;
    observer.base = roofAt(footprints.current, event.lonLat);
    show(view, observers);
  });
  show(view, observers);
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const observers = useRef<Observer[]>([]);
  const footprints = useRef<Footprint[]>([]);
  const [buildings, setBuildings] = useState<unknown>();
  const layers = useMemo(
    (): MapLayer[] =>
      buildings
        ? [{ id: 'buildings', type: 'extrusions', data: buildings, height: prop('hauteur', 6), color: '#e4e1d8' }]
        : [],
    [buildings],
  );

  // Once the map is there: the buildings read, then the first observer on the Sacré-Cœur's forecourt
  const ready = (view: IsardMapViewHandle) => {
    fetch(BUILDINGS)
      .then((response) => response.json())
      .then((data: unknown) => {
        footprints.current = footprintsOf(data);
        setBuildings(data);
        add(view, observers.current, footprints, [2.34305, 48.88615]);
      })
      .catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        layers={layers}
        onReady={ready}
        onClick={({ lonLat }) => {
          if (map.current && lonLat) add(map.current, observers.current, footprints, lonLat);
        }}
      />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Viewshed', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Viewshed', { rootTag: root as unknown as RootTag, initialProps: {} });
