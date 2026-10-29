/**
 * Rising water in a React Native app: the Seine rising through Paris, its water painted over the ground by a ground
 * shader from the IGN's terrain model (RGE ALTI, read once in the map's page as a grid of altitudes) wherever a level
 * stands over it, coloured by its depth, the BD TOPO buildings standing in it, through isard's API from the app (the
 * view's `api`). The level is set on the Austerlitz scale, as Paris reads the Seine: the flood of June 2016. A tap
 * tells the water's depth there in a sheet of React Native views. The level is flat (a "bathtub" model).
 */
import { IsardMapView, type IsardMapViewHandle, js, prop, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';
import { BOUNDS, depthText, LEVELS, SCALE_ZERO, WATER_SHADER } from '../../shared/flood.ts';

const OPTIONS = {
  center: [2.3467, 48.8545],
  zoom: 15.2,
  pitch: 55,
  bearing: -25,
  basemap: 'ign-plan-grey-vector',
  terrain: { model: 'ign' },
};

/** Points of the grid across (about 7 metres apart on the ground), and down as many as square cells take */
const COLUMNS = 1400;
const RADIUS = 6378137;
const mercatorX = (lon: number) => ((lon * Math.PI) / 180) * RADIUS;
const mercatorY = (lat: number) => Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360)) * RADIUS;

/** The grid in EPSG:3857: its box, the size of a cell (what the shader's offsets are in), its rows */
const [WEST, SOUTH, EAST, NORTH] = BOUNDS;
const BOX = [mercatorX(WEST), mercatorY(SOUTH), mercatorX(EAST), mercatorY(NORTH)];
const CELL = (mercatorX(EAST) - mercatorX(WEST)) / COLUMNS;
const ROWS = Math.round((mercatorY(NORTH) - mercatorY(SOUTH)) / CELL);
const TERRAIN_URL =
  'https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap' +
  '&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857' +
  `&BBOX=${BOX.join(',')}&WIDTH=${COLUMNS}&HEIGHT=${ROWS}&FORMAT=image/x-bil;bits=32`;

/** The level of June 2016, metres above the IGN's sea level */
const LEVEL = SCALE_ZERO + (LEVELS.find(({ name }) => name === 'June 2016')?.scale ?? 0);

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [depth, setDepth] = useState<string>();

  // The buildings and the water drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    api.vectorTiles({ style: ref('PLAN_STYLES.grey') }).extrusions({ height: prop('hauteur', 8), color: '#e4e1d8' });
    // The terrain read in the page (raw floats, row after row from the north) as the shader's texture; the uniforms'
    // names as WGSL reads them (`u.level`)
    api.addGround({
      anchor: [WEST, NORTH],
      bounds: BOUNDS,
      code: WATER_SHADER,
      textures: js(
        `fetch('${TERRAIN_URL}').then((r) => r.arrayBuffer()).then((b) => ({ ` +
          `terrain: { format: 'r32f', width: ${COLUMNS}, height: ${ROWS}, data: new Float32Array(b) } }))`,
      ),
      uniforms: { level: LEVEL, cell: CELL, size: [COLUMNS, ROWS] },
    });
    // Another level: the ground's `setUniform('level', SCALE_ZERO + 8.62)`, January 1910
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // The water's depth at a tap, from the relief the map holds there
        onClick={async ({ lonLat }) => {
          const view = map.current;

          if (!view || !lonLat) return;

          const ground = await view.valueOf(view.api.elevationAt(lonLat));

          setDepth(typeof ground === 'number' ? depthText(Math.max(0, LEVEL - ground)) : undefined);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>
          The Seine at {(LEVEL - SCALE_ZERO).toFixed(2)} m on the Austerlitz scale ({LEVEL.toFixed(2)} m NGF)
        </Text>
        <Text style={styles.detail}>{depth ?? 'Tap the map for the depth of the water'}</Text>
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
    padding: 14,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  title: { fontSize: 16, fontWeight: '600', color: '#1d2433' },
  detail: { marginTop: 2, color: '#5b6475' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Flood', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Flood', { rootTag: root as unknown as RootTag, initialProps: {} });
