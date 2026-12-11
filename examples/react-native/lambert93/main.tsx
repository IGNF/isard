/**
 * Data in Lambert-93 on a Web Mercator map, in a React Native app: the Géoplateforme's PLAN IGN as served in its
 * Lambert-93 tile matrix set (2154_10cm_6_20), reprojected by the map's workers, over OpenFreeMap's basemap; the
 * arrondissements of Paris from its WFS; a GPX file: a boat trip down the Seine and its bridges, read by the layers
 * themselves, through isard's API from the app (the view's `api`, `module`).
 */
import { IsardMapView, type IsardMapViewHandle, js, ref } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = {
  center: [2.317, 48.8595],
  zoom: 13.2,
  projection: 'mercator',
  attributionControl: { customAttribution: ref('isard/geoplateforme:IGN_ATTRIBUTION') },
};

/** The GPX file next to the TypeScript example (the page is examples/react-native/lambert93/), as the WebView's page
 * reaches it */
const GPX_URL = new URL('../../lambert93/seine.gpx', globalThis.location?.href ?? 'http://localhost/').href;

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
    // Working in Lambert-93: its kilometric grid kept to its area of use, that area's rectangle shaded under it, the
    // pointer's coordinates in it, the compass facing its north; Web Mercator's grid to compare
    api.addCrsGrid({ crs: 'EPSG:3857', color: '#c2410c', opacity: 0.8, labels: false });
    api.addCrsGrid({ crs: 'EPSG:2154', footprint: { color: '#2563eb' } });
    api.addControl(view.make('NavigationControl', { north: 'EPSG:2154' }), 'top-right');
    api.addControl(view.make('CoordinatesControl', { crs: 'EPSG:2154' }), 'bottom-left');

    // The arrondissements in Lambert-93 (EPSG:2154), as the Géoplateforme gives them: the map reprojects them
    const arrondissements = geoplateforme.geoplateformeWfs(
      'ADMINEXPRESS-COG.LATEST:arrondissement_municipal',
      [2.25, 48.83, 2.4, 48.89],
      { srsName: 'EPSG:2154' },
    );

    api.addLines({ data: arrondissements, color: '#7a2e8e', width: 2.5, dash: [2, 1.5] });

    // A GPX file, read by the layers: the track as a line, the waypoints (the bridges) as discs and labels
    const trip = { url: GPX_URL, format: 'gpx' };
    api.addLines({ data: trip, color: '#fff', width: 7, opacity: 0.9 });

    api.addLines({ data: trip, color: '#1764c4', width: 3.5 });
    const bridges = api.addCircles({ data: trip, color: '#fff', radius: 5, strokeColor: '#1764c4', strokeWidth: 2.5 });
    // The labels take the waypoints, once the discs' layer has read the file (the calls run in order)
    bridges.whenLoaded();
    api.addSymbols({
      data: view.get(bridges, 'features'),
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

mount('Lambert93', App);
