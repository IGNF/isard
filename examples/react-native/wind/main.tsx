/**
 * Wind in a React Native app: the wind 10 m above the ground over the whole world through a day, from the model's own
 * file (NOAA's GFS, its run of 22 October 2026 at 00:00 UTC, every 6 hours to the next midnight, every degree, in
 * GRIB2) read in a worker (`readGrids`), its components paired by time (`windFields`), as particles carried by it
 * (`addFlow` with its `fields`), their trails colored by its speed, on the globe, through isard's API from the app (the
 * view's `api`). Between two of the model's hours, the field goes from one to the other (`setTime`). The particles are
 * born in the view and move at the same speed on screen at any zoom.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [-30, 45], zoom: 2.4, basemap: 'osm-dark' };

/** The model's run: 22 October 2026 at 00:00 UTC */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
/** The model's file next to the TypeScript example, as an absolute URL: the map's page reads it from elsewhere */
const GRIB = new URL('../../wind/gfs-wind-10m.grib2', location.href).href;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The wind drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // Its 10 m wind's east and north components at 0, 6, 12, 18 and 24 hours, paired by time (kept in the page)
    const fields = view.module('isard').windFields(view.api.readGrids(GRIB));

    view.api.addFlow({ fields, time: new Date(RUN + 6 * HOUR), playing: true });
    // Another hour: the flow's `setTime(new Date(RUN + 15 * HOUR))`; `pause()`, `play()`
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Wind', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Wind', { rootTag: root as unknown as RootTag, initialProps: {} });
