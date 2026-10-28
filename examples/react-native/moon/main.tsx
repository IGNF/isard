/**
 * The Moon in a React Native app: NASA's LRO mosaic on its relief, the Apollo landing sites marked and named
 * (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them), a flight down to the crater Tycho (the view's
 * ref).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, prop } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

/** The sites: name, longitude, latitude, whether the label goes west (away from its neighbour) */
const LANDINGS: [name: string, lon: number, lat: number, west: boolean][] = [
  ['Apollo 11', 23.473, 0.674, false],
  ['Apollo 12', -23.422, -3.012, true],
  ['Apollo 14', -17.471, -3.645, false],
  ['Apollo 15', 3.634, 26.132, false],
  ['Apollo 16', 15.5, -8.973, false],
  ['Apollo 17', 30.772, 20.191, false],
];

const SITES = {
  type: 'FeatureCollection',
  features: LANDINGS.map(([name, lon, lat, west]) => ({
    type: 'Feature',
    // The label on the side away from its neighbour
    properties: { name, anchor: west ? 'right' : 'left', offset: [west ? -0.6 : 0.6, 0] },
    geometry: { type: 'Point', coordinates: [lon, lat] },
  })),
};

const OPTIONS = { body: 'moon', center: [5, 0], zoom: 1.2, maxPitch: 75, terrain: true };

const LAYERS: MapLayer[] = [
  {
    id: 'mosaic',
    type: 'raster',
    url: 'https://trek.nasa.gov/tiles/Moon/EQ/LRO_WAC_Mosaic_Global_303ppd_v02/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
    grid: 'equirectangular',
    maxZoom: 8,
    attribution:
      '<a href="https://trek.nasa.gov/moon/">NASA Moon Trek</a>: LRO WAC mosaic, NASA/GSFC/Arizona State University',
  },
  { id: 'sites', type: 'circles', data: SITES, color: '#ffcc33', radius: 4, strokeColor: '#1d2433', strokeWidth: 1.5 },
  {
    id: 'names',
    type: 'symbols',
    data: SITES,
    text: prop('name'),
    size: 12,
    color: '#fff',
    haloColor: '#1d2433',
    haloWidth: 1.5,
    anchor: prop('anchor'),
    offset: prop('offset'),
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // A flight down to the crater Tycho, once: the call waits for the map
  useEffect(() => {
    map.current?.flyTo({ center: [-11.4, -42.6], zoom: 7.4, pitch: 62, bearing: 180 }, 6000).catch(() => undefined);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} layers={LAYERS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Moon', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Moon', { rootTag: root as unknown as RootTag, initialProps: {} });
