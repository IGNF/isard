/**
 * Inside a shopping mall in a React Native app: Westfield Les 4 Temps at La Défense, its five floors stacked as they
 * stand, as OpenStreetMap maps them indoors (`indoor=*`, a `level` each): the shops colored by what they sell, their
 * walls, the corridors, the escalators and stairs climbing from floor to floor, the lifts, the toilets, the
 * information desks and the entrances, raised as geometry (extrusions) over the city's vector map, named at their
 * floor (symbols with a `height`), through isard's API from the app (the view's `api`). A tap tells what is there in a
 * popup. The features' style is that of `examples/mall/indoor.ts`, computed in the app into their properties.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, js, prop, ref } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import {
  CAMERA,
  describe,
  type Indoor,
  indoorBase,
  indoorColor,
  indoorHeight,
  isNamed,
  nameHeight,
  nameText,
} from '../../mall/indoor.ts';

const OPTIONS = { ...CAMERA, basemap: 'none' };

/** The mall's features next to the TypeScript example */
const MALL = new URL('../../mall/les-4-temps.geojson', location.href);

interface IndoorFeature {
  type: 'Feature';
  properties: Indoor;
  geometry: unknown;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** An indoor feature's properties: its kind and its floors */
const isIndoor = (value: unknown): value is Indoor =>
  isRecord(value) && typeof value.kind === 'string' && typeof value.level === 'number' && typeof value.top === 'number';

const isIndoorFeature = (value: unknown): value is IndoorFeature => isRecord(value) && isIndoor(value.properties);

/** The mall's features, as the file has them */
const featuresOf = (value: unknown): IndoorFeature[] =>
  isRecord(value) && Array.isArray(value.features) ? value.features.filter(isIndoorFeature) : [];

/** What a tap picked: a feature with its properties */
const isPicked = (value: unknown): value is { feature: { properties: Indoor } } =>
  isRecord(value) && isRecord(value.feature) && isIndoor(value.feature.properties);

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const indoor = useRef<IsardObject>(undefined);
  const popup = useRef<IsardObject>(undefined);

  // The city and the mall drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.positron') });

    // The city flat around it (its buildings would hide the mall), its streets and places named but not its points
    // of interest (the shops are the mall's)
    tiles.vectors({ layers: js("(l) => l.type !== 'fill-extrusion'") });
    tiles.labels({ layers: js("(l) => !l.id.startsWith('poi')") });
    popup.current = view.make('Popup');

    // Once read, the features over the vector map: their style computed into their properties
    fetch(MALL)
      .then((response) => response.json())
      .then((data: unknown) => {
        const features = featuresOf(data);
        // The file's attribution kept with its features
        const attribution = isRecord(data) ? data.attribution : undefined;

        indoor.current = view.api.addExtrusions({
          data: {
            type: 'FeatureCollection',
            attribution,
            features: features.map((f) => ({
              ...f,
              properties: {
                ...f.properties,
                base: indoorBase(f.properties),
                height: indoorHeight(f.properties),
                color: indoorColor(f.properties),
              },
            })),
          },
          base: prop('base'),
          height: prop('height'),
          color: prop('color'),
        });

        // The shops with a name and the facilities, named over their walls
        const named = features
          .filter((f) => isNamed(f.properties))
          .map((f) => {
            const p = f.properties;
            const room = p.kind === 'room';

            return {
              ...f,
              properties: {
                ...p,
                text: nameText(p),
                nameHeight: nameHeight(p),
                size: room ? 11 : 10,
                textColor: room ? '#2b2f38' : indoorColor(p),
              },
            };
          });

        view.api.addSymbols({
          data: { type: 'FeatureCollection', features: named },
          text: prop('text'),
          height: prop('nameHeight'),
          size: prop('size'),
          color: prop('textColor'),
          haloColor: '#ffffff',
          haloWidth: 1.5,
          maxWidth: 7,
        });
      })
      .catch(() => undefined);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // What a tap hits, in a popup there: a shop, a way between floors, a facility; away elsewhere
        onClick={async ({ point, lonLat }) => {
          const view = map.current;

          if (!view || !indoor.current || !popup.current) return;

          const hit = await view.valueOf(view.api.pickFeature(point, { layers: [indoor.current] }));
          const text = isPicked(hit) ? describe(hit.feature.properties) : undefined;

          if (text && lonLat) popup.current.setLonLat(lonLat).setText(text).addTo(view.api);
          else popup.current.remove();
        }}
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
AppRegistry.registerComponent('Mall', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Mall', { rootTag: root as unknown as RootTag, initialProps: {} });
