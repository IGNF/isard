/**
 * Tiles carried in MBTiles files in a React Native app (#267): Briançon's area as PLAN IGN's images and as
 * OpenFreeMap's vector tiles, each file read in place by range requests in the map's page (`addMbtiles` through
 * isard's API from the app: the view's `api`). A button per file: each a new view (a new `key`), the file its map.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { CAMERA, FILES, type FileKind, KINDS, NAMES } from '../../shared/mbtiles.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, basemap: 'none', projection: 'mercator' };

const App = () => {
  const [kind, setKind] = useState<FileKind>('images');
  const ready = ({ api }: IsardMapViewHandle) => {
    api.addMbtiles({ url: FILES[kind] });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView key={kind} style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        {KINDS.map((k) => (
          <Pressable key={k} style={[styles.button, k === kind && styles.on]} onPress={() => setKind(k)}>
            <Text style={[styles.label, k === kind && styles.onLabel]}>{NAMES[k]}</Text>
          </Pressable>
        ))}
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: {
    position: 'absolute',
    left: 12,
    right: 12,
    bottom: 12,
    flexDirection: 'row',
    gap: 8,
    padding: 10,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  button: { flex: 1, paddingVertical: 8, borderRadius: 8, alignItems: 'center', backgroundColor: '#eef1f6' },
  on: { backgroundColor: '#2f5fd0' },
  label: { fontSize: 14, color: '#1d2433' },
  onLabel: { color: '#fff', fontWeight: '600' },
});

mount('Mbtiles', App);
