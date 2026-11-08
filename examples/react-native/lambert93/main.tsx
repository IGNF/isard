/**
 * Data in Lambert-93 on a Web Mercator map, in a React Native app: the Géoplateforme's PLAN IGN as served in its
 * Lambert-93 tile matrix set (2154_10cm_6_20), reprojected by the map's workers, over OpenFreeMap's basemap; the
 * arrondissements of Paris from its WFS; a GPX file: a boat trip down the Seine and its bridges, through isard's API
 * from the app (the view's `api`, `module`).
 */
import { IsardMapView, type IsardMapViewHandle, js, ref } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.317, 48.8595],
  zoom: 13.2,
  projection: 'mercator',
  attributionControl: { customAttribution: ref('isard/geoplateforme:IGN_ATTRIBUTION') },
};

/** The GPX file next to the TypeScript example (the page is examples/react-native/lambert93/) */
const GPX_URL = '../../lambert93/seine.gpx';

const App = () => {
  // The layers drawn by isard's API once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;
    const geoplateforme = view.module('isard/geoplateforme');

    // PLAN IGN in its Lambert-93 grid, reprojected, under the layers added after it; in its Web Mercator grid, as the
    // engine draws it: geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2', { matrixSet: 'PM', format: 'image/png' })
    const plan = geoplateforme.geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', {
      matrixSet: '2154_10cm_6_20',
      format: 'image/jpeg',
      opacity: 0.6,
    });

    // Its opacity: the handle's `.setStyle({ opacity: 0.9 })`
    api.addRaster(plan);
    // Working in Lambert-93: its kilometric grid, the pointer's coordinates in it, the compass facing its north
    api.addCrsGrid({ crs: 'EPSG:2154' });
    api.addControl(view.make('NavigationControl', { north: 'EPSG:2154' }), 'top-right');
    api.addControl(view.make('CoordinatesControl', { crs: 'EPSG:2154' }), 'bottom-left');

    // The arrondissements in Lambert-93 (EPSG:2154), as the Géoplateforme gives them: the map reprojects them
    const arrondissements = geoplateforme.geoplateformeWfs(
      'ADMINEXPRESS-COG.LATEST:arrondissement_municipal',
      [2.25, 48.83, 2.4, 48.89],
      { srsName: 'EPSG:2154' },
    );

    api.addLines({ data: arrondissements, color: '#7a2e8e', width: 2.5, dash: [2, 1.5] });

    // A GPX file, read by isard: the track as a line, the waypoints (the bridges) as discs and labels
    fetch(GPX_URL)
      .then((response) => response.text())
      .then((text) => {
        const trip = view.module('isard/formats').parseGpx(text);

        api.addLines({ data: trip, color: '#fff', width: 7, opacity: 0.9 });
        api.addLines({ data: trip, color: '#1764c4', width: 3.5 });
        api.addCircles({ data: trip, color: '#fff', radius: 5, strokeColor: '#1764c4', strokeWidth: 2.5 });
        api.addSymbols({
          data: trip,
          text: js("(p) => String(p.name ?? '')"),
          // The waypoints: those with a time of their own
          filter: js('(p) => p.time !== undefined'),
          size: 12,
          color: '#0f3d7a',
          haloColor: '#fff',
          haloWidth: 1.5,
          // Above and below the river in turn, over the basemap's labels of the river
          anchor: js("(_, i) => (i % 2 ? 'top' : 'bottom')"),
          offset: js('(_, i) => [0, i % 2 ? 0.7 : -0.7]'),
          overlap: true,
        });
      })
      .catch(() => undefined);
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
AppRegistry.registerComponent('Lambert93', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Lambert93', { rootTag: root as unknown as RootTag, initialProps: {} });
