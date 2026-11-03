/**
 * LiDAR HD over France in a React Native app: the IGN's survey of the whole country, finer as the camera comes down.
 * From the whole country to zoom 14, one of its models shaded (the Géoplateforme's WMTS: the surface, the ground or
 * the heights, chosen in the sheet) under the survey's footprints
 * (`LIDAR_HD_FOOTPRINTS`); from zoom 14, the points of
 * the tiles of a square kilometre around the center (`lidarHd()`, made in the page: their COPC files opened as the
 * camera moves, the nearest first, traversed as one). Places to fly to, in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, ref } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { MODEL_SET, MODELS, PLACES, POINTS_ZOOM } from '../../shared/lidar-hd.ts';

const OPTIONS = { center: [2.6, 46.6], zoom: 5.4, basemap: 'ign-plan-grey', terrain: 'ign', projection: 'mercator' };

const App = () => {
  const map = useRef<{ view: IsardMapViewHandle; blocks: IsardObject; shaded: IsardObject }>(undefined);
  const [model, setModel] = useState(0);

  /** A model shaded, under the footprints */
  const shade = (view: IsardMapViewHandle, blocks: IsardObject | undefined, i: number) => {
    const shaded = view.api.addRaster(
      view.module('isard').geoplateformeWmts(MODELS[i]?.layer, { matrixSet: MODEL_SET, opacity: 0.85 }),
    );

    if (blocks) shaded.moveBefore(blocks);

    return shaded;
  };

  // The first model, the footprints and the points added once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const shaded = shade(view, undefined, 0);
    const blocks = view.api
      .vectorTiles({ style: ref('LIDAR_HD_FOOTPRINTS.blocks'), attribution: ref('IGN_ATTRIBUTION') })
      .raster();

    view.api
      .vectorTiles({ style: ref('LIDAR_HD_FOOTPRINTS.tiles'), attribution: ref('IGN_ATTRIBUTION') })
      .raster({ minZoom: 11 });
    view.api.addPointCloud(view.module('isard').lidarHd({ minZoom: POINTS_ZOOM }));
    map.current = { view, blocks, shaded };
  };

  // Another model, in the place of the last
  const choose = (i: number) => {
    const page = map.current;

    if (!page) return;
    page.shaded.remove();
    map.current = { ...page, shaded: shade(page.view, page.blocks, i) };
    setModel(i);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>LiDAR HD over France: points from zoom {POINTS_ZOOM}</Text>
        <View style={styles.places}>
          {MODELS.map(({ name }, i) => (
            <Pressable key={name} style={[styles.place, i === model && styles.on]} onPress={() => choose(i)}>
              <Text style={[styles.label, i === model && styles.onLabel]}>{name}</Text>
            </Pressable>
          ))}
        </View>
        <View style={styles.places}>
          {PLACES.map(({ name, ...camera }) => (
            <Pressable key={name} style={styles.place} onPress={() => map.current?.view.api.flyTo(camera)}>
              <Text style={styles.label}>{name}</Text>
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
  places: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 8 },
  place: { paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, borderColor: '#ccd1da' },
  label: { color: '#1d2433', fontSize: 13 },
  on: { backgroundColor: '#1d2433', borderColor: '#1d2433' },
  onLabel: { color: '#ffffff' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('LidarHd', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('LidarHd', { rootTag: root as unknown as RootTag, initialProps: {} });
