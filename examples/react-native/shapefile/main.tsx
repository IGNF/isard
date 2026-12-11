/**
 * A Shapefile in a React Native app: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in
 * Lambert-93, read by the layers themselves in the page (from its URL, reprojected from its `.prj`), colored by their
 * population through a ramp, outlined, named. The fills are added through the view's `api`; the app reads their features
 * back for the values and the names (`<IsardMapView>`'s `layers`).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, prop } from 'isard-react-native';
import { useMemo, useState } from 'react';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = { center: [4.87, 45.79], zoom: 10.4, projection: 'mercator' };

/** The Shapefile next to the TypeScript example (the page is examples/react-native/shapefile/), as the WebView's page
 * reaches it */
const SHAPEFILE_URL = new URL('../../shapefile/communes-lyon.zip', globalThis.location?.href ?? 'http://localhost/')
  .href;

/** GeoJSON features, their properties as the Shapefile's columns name them */
interface Features {
  type: 'FeatureCollection';
  features: { properties: Record<string, unknown> | null }[];
}

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/** The Shapefile as the layers read it, in a worker of the page */
const COMMUNES = { url: SHAPEFILE_URL, format: 'shapefile' };

/** The map's layers: the communes outlined, named */
const layersOf = (communes: Features): MapLayer[] => [
  {
    id: 'outlines',
    type: 'lines',
    data: COMMUNES,
    color: '#fff',
    width: [
      [9, 0.5],
      [14, 2],
    ],
  },
  {
    id: 'names',
    type: 'symbols',
    data: communes,
    text: prop('nom_offici'),
    size: [
      [10, 10],
      [14, 14],
    ],
    color: '#1d2433',
    haloColor: '#fff',
    haloWidth: 1.5,
    minZoom: 10.5,
  },
];

const App = () => {
  const [communes, setCommunes] = useState<Features>();
  const layers = useMemo(() => (communes ? layersOf(communes) : []), [communes]);

  // The communes filled by their population through a ramp, read by the layer in the page; their features given back
  // to the app once read, for the values and the names
  const ready = (view: IsardMapViewHandle) => {
    const fills = view.api.addFills({
      data: COMMUNES,
      color: '#999',
      opacity: 0.6,
      ramp: [
        [0, '#fff5eb'],
        [5_000, '#fdbe85'],
        [20_000, '#fd8d3c'],
        [100_000, '#d94701'],
        [500_000, '#7f2704'],
      ],
    });

    fills.whenLoaded();
    view
      .valueOf(view.api.get(fills, 'features'))
      .then((features) => {
        const communes = { type: 'FeatureCollection', features };

        if (!isFeatures(communes)) return;

        // One value per feature, colored by the ramp
        fills.setValues(
          communes.features.map(({ properties }) =>
            typeof properties?.population === 'number' ? properties.population : null,
          ),
        );
        setCommunes(communes);
      })
      .catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} layers={layers} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('Shapefile', App);
