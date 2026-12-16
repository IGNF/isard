/**
 * A drone's video in a React Native app: a video thrown onto the ground from the camera each frame was taken from, as
 * its KLV metadata says (MISB ST 0601), `addVideo` with `klv` through isard's API from the app, the camera following
 * the video's time; Esri's sample video for Full Motion Video, a truck followed on the Interstate 25 south of Cheyenne
 * (Wyoming), over the NAIP's aerial photography and the Terrain Tiles' relief. The map opens where the video starts,
 * from the drone's side, as the TypeScript version does; the video plays in the map's page, out of the app's reach, so
 * the map does not follow the frame.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, IMAGERY, KLV, VIDEO } from '../../shared/drone-video.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, terrain: {}, projection: 'mercator' };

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

mount('DroneVideo', App);
