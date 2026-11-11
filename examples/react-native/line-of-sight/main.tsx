/**
 * Lines of sight in a React Native app: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the
 * summits round it and Courmayeur past the massif are seen (`addLineOfSight` through isard's API from the app), each
 * line green up to the first surface in the way and red past it, on the IGN relief over the worldwide Terrain Tiles
 * and its orthophotos over Sentinel-2, each point named; what each
 * measured, given back to
 * the app (`measure`, `valueOf`) and listed in React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';
import { CAMERA, FROM, NAMES, SENTINEL, TARGETS, TERRAIN } from '../../shared/line-of-sight.ts';

const OPTIONS = { ...CAMERA, basemap: 'none', terrain: TERRAIN, projection: 'mercator' };

const isMeasure = (value: unknown): value is { visible: boolean; distance: number } =>
  typeof value === 'object' && value !== null && 'visible' in value && 'distance' in value;

const App = () => {
  const [lines, setLines] = useState<string[]>([]);

  // The lines drawn by isard's API once the map is there, what each measured read back
  const ready = (view: IsardMapViewHandle) => {
    view.api.addRaster(SENTINEL);
    view.api.addRaster(view.module('isard').geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }));
    view.api.addSymbols({ ...NAMES, text: js("(p) => String(p.name ?? '')") });
    TARGETS.forEach(([name, to]) => {
      view
        .valueOf(view.api.addLineOfSight({ from: FROM, to }).measure())
        .then((result) => {
          if (isMeasure(result)) {
            const km = (result.distance / 1000).toFixed(1);

            setLines((listed) => [...listed, `${name}: ${result.visible ? 'seen' : 'hidden'}, ${km} km`]);
          }
        })
        .catch(() => undefined);
    });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        {lines.map((line) => (
          <Text key={line}>{line}</Text>
        ))}
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: { padding: 8, backgroundColor: '#fff' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('LineOfSight', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('LineOfSight', { rootTag: root as unknown as RootTag, initialProps: {} });
