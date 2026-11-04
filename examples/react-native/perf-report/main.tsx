/**
 * The performance report of a map in a React Native app: the Lille photomesh over the IGN orthophoto, turning slowly,
 * a report recorded every few seconds in the page (`map.report()`, called through the view's ref and answered as
 * JSON), shown in React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useEffect, useState } from 'react';
import { AppRegistry, type RootTag, ScrollView, StyleSheet, Text, View } from 'react-native';
import { CAMERA, PHOTOMESH, type ReportLike, reportLines, SECONDS, TURN_MS } from '../../shared/perf-report.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' };

const LAYERS: MapLayer[] = [{ id: 'photomesh', type: 'tiles3d', url: PHOTOMESH, maxScreenSpaceError: 8 }];

/** A report, as the page answers it */
const isReport = (value: unknown): value is ReportLike =>
  typeof value === 'object' && value !== null && 'frames' in value && 'requests' in value && 'causes' in value;

const App = () => {
  const [view, setView] = useState<IsardMapViewHandle>();
  const [report, setReport] = useState<ReportLike>();

  // Reports one after the other while the camera turns, until the app goes
  useEffect(() => {
    if (!view) return;

    let live = true;
    const run = async () => {
      while (live) {
        const { bearing } = await view.getCamera();

        await view.easeTo({ bearing: bearing + 360 }, TURN_MS);

        const recorded = await view.valueOf(view.api.report({ seconds: SECONDS }));

        if (live && isReport(recorded)) setReport(recorded);
      }
    };

    void run();

    return () => {
      live = false;
    };
  }, [view]);

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} layers={LAYERS} onReady={setView} />
      <ScrollView style={styles.panel}>
        <Text style={styles.title}>Performance report</Text>
        {report ? (
          reportLines(report).map(({ title, lines }) => (
            <Text key={title} style={styles.section}>
              <Text style={styles.strong}>{title}</Text>
              {lines.map((line) => `\n${line}`).join('')}
            </Text>
          ))
        ) : (
          <Text>Recording…</Text>
        )}
      </ScrollView>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 2 },
  panel: { flex: 1, padding: 12 },
  title: { fontSize: 17, fontWeight: '600', marginBottom: 6 },
  section: { marginBottom: 8, fontSize: 13 },
  strong: { fontWeight: '600' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('PerfReport', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('PerfReport', { rootTag: root as unknown as RootTag, initialProps: {} });
