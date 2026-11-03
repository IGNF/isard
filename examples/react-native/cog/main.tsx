/**
 * Cloud-Optimized GeoTIFF in a React Native app: the Mont Blanc from two COGs read by range requests, no tile server,
 * an image of Sentinel-2 (UTM 31N, 10 m) over the relief of the Copernicus DEM (the map's `terrain`, a `.tif`), or the
 * DEM's altitudes colored by a ramp: a layer of the view (`<IsardMapView>`'s `layers`: plain data, as the WebView
 * takes them), chosen in the sheet.
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { CAMERA, DEM, LAYERS } from '../../shared/cog.ts';

const OPTIONS = { ...CAMERA, basemap: 'osm-positron', terrain: { url: DEM }, projection: 'mercator' };

/** Each layer as the view takes it */
const VIEW_LAYERS: MapLayer[][] = LAYERS.map(({ name, raster }) => [{ id: name, type: 'raster', ...raster }]);

const App = () => {
  const [shown, setShown] = useState(0);

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} layers={VIEW_LAYERS[shown] ?? []} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Cloud-Optimized GeoTIFF: the Mont Blanc</Text>
        <View style={styles.choices}>
          {LAYERS.map(({ name }, i) => (
            <Pressable key={name} style={[styles.choice, i === shown && styles.on]} onPress={() => setShown(i)}>
              <Text style={[styles.label, i === shown && styles.onLabel]}>{name}</Text>
            </Pressable>
          ))}
        </View>
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: {
    position: 'absolute',
    left: 12,
    right: 12,
    bottom: 12,
    padding: 14,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433' },
  choices: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 8 },
  choice: { paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, borderColor: '#ccd1da' },
  label: { color: '#1d2433', fontSize: 13 },
  on: { backgroundColor: '#1d2433', borderColor: '#1d2433' },
  onLabel: { color: '#ffffff' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Cog', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Cog', { rootTag: root as unknown as RootTag, initialProps: {} });
