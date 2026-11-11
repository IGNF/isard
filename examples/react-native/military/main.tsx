/**
 * A tactical situation in a React Native app (#266): units drawn as their military symbols from their codes and the
 * plan's tactical graphics from their codes and control points, through `isard/military` called in the page (the
 * view's `module`), milsymbol the page's (`ref('milsymbol:default')`), each symbol's designation from its properties
 * (`js`: code run in the page). Made up for the example.
 */
import { IsardMapView, type IsardMapViewHandle, js, prop, ref } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, GRAPHICS, SIZE, UNITS } from '../../shared/military.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-plan', projection: 'mercator' };

const App = () => {
  // The plan, then the units, once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const military = view.module('isard/military');

    military.addTacticalGraphics(
      view.api,
      military.mergeTactical(GRAPHICS.map((g) => military.tacticalGraphic(g.sidc, g.points, g.options ?? {}))),
    );
    military.addMilitarySymbols(view.api, {
      milsymbol: ref('milsymbol:default'),
      data: UNITS,
      sidc: prop('sidc'),
      symbol: js('(p) => ({ uniqueDesignation: p.name })'),
      size: SIZE,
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

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Military', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Military', { rootTag: root as unknown as RootTag, initialProps: {} });
