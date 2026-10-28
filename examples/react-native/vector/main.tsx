/**
 * Vector basemaps in a React Native app: OpenFreeMap's Positron drawn from its vector tiles (OpenStreetMap data, the
 * OpenMapTiles schema), and a subset of the style on its own raster layer, restyled: the rivers and water areas in a
 * strong blue, over the basemap (they could go over a flood layer). Or the style's own water layers drawn as geometry
 * (`vectors()`): sharp at any zoom, recolored without cutting the tiles again, a river picked by a tap and named in a
 * popup, through isard's API from the app (the view's `api`, `make`).
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, js } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const BLUE = '#2f7fc4';

const OPTIONS = { center: [1.909, 47.902], zoom: 13, basemap: 'osm-positron', projection: 'mercator' };

/** The name of a feature picked, if it has one */
const nameOf = (hit: unknown): string | undefined => {
  if (typeof hit !== 'object' || hit === null || !('feature' in hit)) return undefined;

  const { feature } = hit;

  if (typeof feature !== 'object' || feature === null || !('properties' in feature)) return undefined;

  const { properties } = feature;

  if (typeof properties !== 'object' || properties === null || !('name' in properties)) return undefined;

  return typeof properties.name === 'string' ? properties.name : undefined;
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const water = useRef<IsardObject>(undefined);
  const popup = useRef<IsardObject>(undefined);

  // The rivers drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // The rivers of the basemap's data, drawn by their own layers (the style's source and its source layers)
    const tiles = view.api.vectorTiles();

    tiles.raster({
      layers: js('() => false'),
      extraLayers: [
        {
          id: 'water',
          type: 'fill',
          'source-layer': 'water',
          paint: { 'fill-color': BLUE, 'fill-opacity': 0.55 },
        },
        {
          id: 'rivers',
          type: 'line',
          'source-layer': 'waterway',
          layout: { 'line-cap': 'round', 'line-join': 'round' },
          paint: {
            'line-color': BLUE,
            'line-width': {
              stops: [
                [10, 1],
                [16, 5],
              ],
            },
          },
        },
      ],
    });

    // The same rivers as geometry: the style's water layers (Positron's `water` and `waterway`), recolored at run time
    water.current = tiles.vectors({
      layers: js("(layer) => ['water', 'waterway'].includes(layer['source-layer'] ?? '')"),
    });
    water.current.setPaintProperty('water', 'fill-color', BLUE);
    water.current.setPaintProperty('waterway', 'line-color', BLUE);
    water.current.setVisible(false);
    // The rivers as geometry in place of the raster layer: the raster layer's handle `.setStyle({ opacity: 0 })`,
    // `water.current.setVisible(true)`

    popup.current = view.make('Popup');
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // A river or a lake picked: its name in a popup
        onClick={async ({ point, lonLat }) => {
          const view = map.current;

          if (!view || !water.current || !popup.current) return;

          const name = nameOf(await view.valueOf(view.api.pickFeature(point, { layers: [water.current] })));

          if (name && lonLat) popup.current.setLonLat(lonLat).setText(name).addTo(view.api);
          else popup.current.remove();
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
AppRegistry.registerComponent('Vector', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Vector', { rootTag: root as unknown as RootTag, initialProps: {} });
