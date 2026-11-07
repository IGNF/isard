/**
 * A drone's video in a React Native app: a video thrown onto the ground from the camera each frame was taken from, as
 * its KLV metadata says (MISB ST 0601), `addVideo` with `klv` through isard's API from the app, the camera following
 * the video's time; Esri's sample video for Full Motion Video, a truck followed on the Interstate 25 south of Cheyenne
 * (Wyoming), over the NAIP's aerial photography and the Terrain Tiles' relief. The video plays in the map's page, out
 * of the app's reach: the view is the whole stretch of highway, the map not following the frame.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { IMAGERY, KLV, STRETCH, VIDEO } from '../../shared/drone-video.ts';

const OPTIONS = { ...STRETCH, terrain: {}, projection: 'mercator' };

/** The imagery and the video once the map is there */
const ready = (view: IsardMapViewHandle) => {
  view.api.addRaster(IMAGERY);
  view.api.addVideo({ video: VIDEO, klv: KLV });
};

const App = () => (
  <View style={styles.screen}>
    <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('DroneVideo', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('DroneVideo', { rootTag: root as unknown as RootTag, initialProps: {} });
