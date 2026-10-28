/**
 * Mars in a React Native app: a map of another body with an atmosphere. The globe takes Mars's radius and its thin
 * dusty halo, the Viking colour mosaic (MDIM 2.1) comes from NASA's Mars Trek in longitudes and latitudes, reprojected
 * by the workers into Web Mercator tiles; its relief is MOLA's terrain model, from Trek too (`terrain: true` on Mars).
 * Famous sites as circles and labels (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them); a tap flies
 * to the point (the view's ref).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, prop } from 'isard-react-native';
import { useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

// Planetocentric latitudes, longitudes east from -180 to 180 (those of the mosaic), and whether the label goes west
const PLACES: [name: string, lon: number, lat: number, west: boolean][] = [
  ['Olympus Mons', -133.8, 18.65, true],
  ['Valles Marineris', -59.2, -13.9, false],
  ['Curiosity, Gale crater', 137.44, -4.59, false],
  ['Perseverance, Jezero', 77.45, 18.44, false],
  ['Hellas Planitia', 70.5, -42.4, false],
  ['Viking 1', -47.95, 22.27, false],
];

const SITES = {
  type: 'FeatureCollection',
  features: PLACES.map(([name, lon, lat, west]) => ({
    type: 'Feature',
    properties: { name, anchor: west ? 'right' : 'left', offset: [west ? -0.6 : 0.6, 0] },
    geometry: { type: 'Point', coordinates: [lon, lat] },
  })),
};

// Tharsis and Valles Marineris, the whole globe; MOLA's model, credited by the map
const OPTIONS = { body: 'mars', center: [-80, 0], zoom: 1.2, maxPitch: 75, terrain: true };
// Two pitched views over the relief, by the view's ref: from the south, Olympus Mons 21 km high and 600 km wide over
// the plains, its caldera at the top, `flyTo({ center: [-133.6, 15.6], zoom: 6.3, pitch: 66, bearing: 0 }, 5000)`;
// down the canyons of Valles Marineris from the west, some 7 km deep (Tithonium and Ius Chasmata, out of Noctis
// Labyrinthus), `flyTo({ center: [-80, -6.5], zoom: 6.6, pitch: 70, bearing: 100 }, 5000)`

const LAYERS: MapLayer[] = [
  // The global mosaic, 232 m per pixel: levels 0 to 7 of an equirectangular grid
  {
    id: 'mosaic',
    type: 'raster',
    url: 'https://trek.nasa.gov/tiles/Mars/EQ/Mars_Viking_MDIM21_ClrMosaic_global_232m/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
    grid: 'equirectangular',
    maxZoom: 7,
    attribution:
      '<a href="https://trek.nasa.gov/mars/">NASA Mars Trek</a>: Viking MDIM 2.1 colour mosaic, NASA/JPL-Caltech/USGS',
  },
  { id: 'sites', type: 'circles', data: SITES, color: '#8ce8ff', radius: 4, strokeColor: '#2a1610', strokeWidth: 1.5 },
  {
    id: 'names',
    type: 'symbols',
    data: SITES,
    text: prop('name'),
    size: 12,
    color: '#fff',
    haloColor: '#2a1610',
    haloWidth: 1.5,
    anchor: prop('anchor'),
    offset: prop('offset'),
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        layers={LAYERS}
        // A tap: a flight there
        onClick={({ lonLat }) => {
          if (lonLat) map.current?.flyTo({ center: lonLat, zoom: 7, pitch: 45 }, 4000).catch(() => undefined);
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
AppRegistry.registerComponent('Mars', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Mars', { rootTag: root as unknown as RootTag, initialProps: {} });
