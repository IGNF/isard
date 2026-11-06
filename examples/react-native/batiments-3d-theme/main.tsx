/**
 * Bâtiments 3D by an attribute in a React Native app: the IGN's buildings in 3D (3D Tiles) colored by their use (their
 * BD TOPO `usage_1`), a thematic map (`featureColor`, a function of the page given by `js`: each building's color from
 * its properties), through isard's API from the app (the view's `api`). The buildings' heights are altitudes, hence the
 * relief.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.3322, 48.8705],
  zoom: 16.6,
  pitch: 55,
  bearing: -20,
  basemap: 'ign-plan-grey',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};

/** A building's color by its use, a grey for the others */
const BY_USE = js(
  `(p) => ({ 'Résidentiel': '#f4c95d', 'Commercial et services': '#e4572e', 'Industriel': '#4c6085', 'Religieux': '#39a0ed', 'Sportif': '#13c4a3', 'Annexe': '#8fbc8f' })[p.usage_1] ?? '#bdbdbd'`,
);

const App = () => {
  // The buildings drawn by isard's API once the map is there: Bâtiments 3D's URL, its heights altitudes (`geoid`)
  const ready = ({ api }: IsardMapViewHandle) => {
    api.addTiles3d({ url: js('isard.BATIMENTS_3D_URL'), geoid: true, featureColor: BY_USE });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Batiments3dTheme', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Batiments3dTheme', { rootTag: root as unknown as RootTag, initialProps: {} });
