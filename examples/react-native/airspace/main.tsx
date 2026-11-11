/**
 * Airspace volumes over Grenoble in a React Native app (#265): areas between a floor and a ceiling (a `volumes`
 * layer, its floors, ceilings and colors read from each feature's properties, `prop`), each above the relief or the
 * sea, translucent, hidden by the mountains before them. A radar's range rings (isard's `rangeRings`, called in the
 * page: the view's `module`); a flight in space. The areas are made up, not the published airspace.
 */
import { IsardMapView, type IsardMapViewHandle, prop } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { AIRSPACE, CAMERA, FLIGHT_LINE, LABEL, OPACITY, RADAR, RADII, RADIUS, WIDTH } from '../../shared/airspace.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', terrain: { model: 'ign' }, projection: 'mercator' };

const App = () => {
  // The range rings once the map is there: isard's function called in the page, its rings and labels as handles
  const ready = (view: IsardMapViewHandle) => {
    const ranges = view.module('isard').rangeRings(RADAR, RADII);

    view.api.addLines({ data: view.get(ranges, 'rings'), color: '#fff', width: 1.5, dash: [3, 2] });
    view.api.addSymbols({ data: view.get(ranges, 'labels'), text: prop('label'), ...LABEL, size: 11 });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        style={styles.map}
        options={OPTIONS}
        layers={[
          {
            id: 'volumes',
            type: 'volumes',
            data: AIRSPACE,
            color: prop('color'),
            floor: prop('floor'),
            floorReference: prop('floorReference'),
            ceiling: prop('ceiling'),
            ceilingReference: prop('ceilingReference'),
            radius: RADIUS,
            width: WIDTH,
            opacity: OPACITY,
          },
          { id: 'names', type: 'symbols', data: AIRSPACE, text: prop('name'), ...LABEL },
          { id: 'flight', type: 'lines', data: FLIGHT_LINE, color: '#fff', width: 3, altitudeReference: 'sea' },
        ]}
        onReady={ready}
      />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Airspace', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Airspace', { rootTag: root as unknown as RootTag, initialProps: {} });
