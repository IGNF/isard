/**
 * A time for the map in a React Native app: the IGN's orthophotos through the decades over Marne-la-Vallée, from the
 * fields of the 1950s to Disneyland Paris and the town of Val d'Europe, through isard's API from the app (the view's
 * `api`). The raster follows the map's time (`time`: `{time}` in its URL the period's layer, formatted in the page),
 * the time control runs the clock over 76 years (`TimeControl`, `play`).
 */
import { IsardMapView, type IsardMapViewHandle, js, ref } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, FORMAT_JS, ORTHOS, PERIODS, RANGE, SPEED } from '../../shared/time-series.ts';

const OPTIONS = { ...CAMERA, time: RANGE[0], projection: 'mercator' };

const App = () => {
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;

    api.addRaster({
      url: ORTHOS.url,
      maxZoom: ORTHOS.maxZoom,
      attribution: ref('isard/geoplateforme:IGN_ATTRIBUTION'),
      time: { times: PERIODS.map((p) => Date.UTC(p.year, 0, 1)), format: js(FORMAT_JS) },
    });
    api.addControl(
      view.make('TimeControl', { range: RANGE, speed: SPEED, format: js('(time) => String(time.getUTCFullYear())') }),
      'bottom-left',
    );
    api.play();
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
AppRegistry.registerComponent('TimeSeries', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('TimeSeries', { rootTag: root as unknown as RootTag, initialProps: {} });
