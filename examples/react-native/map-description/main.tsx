/**
 * A map in JSON in a React Native app: the description (shared/map-description.json) given to the view as its
 * `options`; a button brings the map to another description (`setSpec` through isard's API from the app: only what
 * changed applied), the description kept by the app and shown.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useRef, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { DESCRIPTION, toggled } from '../../shared/map-description.ts';
import { mount } from '../shared/mount.ts';

const App = () => {
  const view = useRef<IsardMapViewHandle | null>(null);
  const [spec, setSpec] = useState(DESCRIPTION);

  return (
    <View style={styles.screen}>
      <IsardMapView
        style={styles.map}
        options={DESCRIPTION}
        onReady={(ready) => {
          view.current = ready;
        }}
      />
      <View style={styles.panel}>
        <Pressable
          style={styles.button}
          onPress={() => {
            const next = toggled(spec);

            view.current?.api.setSpec(next);
            setSpec(next);
          }}
        >
          <Text style={styles.label}>Other basemap</Text>
        </Pressable>
        <ScrollView style={styles.json}>
          <Text style={styles.code}>{JSON.stringify(spec, null, 2)}</Text>
        </ScrollView>
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  // Over the map, which keeps the whole screen
  panel: {
    position: 'absolute',
    top: 8,
    left: 8,
    width: 300,
    maxHeight: '40%',
    padding: 8,
    borderRadius: 8,
    backgroundColor: '#fff',
  },
  button: {
    alignSelf: 'flex-start',
    paddingVertical: 6,
    paddingHorizontal: 12,
    borderRadius: 6,
    backgroundColor: '#2c3e50',
  },
  label: { color: '#fff' },
  json: { marginTop: 8 },
  code: { fontFamily: 'monospace', fontSize: 11 },
});

mount('MapDescription', App);
