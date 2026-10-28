/**
 * Viewshed over a textured mesh in a React Native app: the photomesh of the Eurométropole de Strasbourg (2022, open
 * data) in 3D Tiles, on the IGN relief (RGE ALTI), around the cathedral, through isard's API from the app (the view's
 * `api`). The mesh's surfaces are drawn into each observer's depth cube as the relief is: its walls and roofs hide what
 * lies behind them, and are tinted seen or hidden. Only the tiles the map loaded for its view hide anything, at the
 * detail chosen for the camera. A tap on the map adds an observer where the tap meets the mesh, on a roof as on the
 * ground (`pickSurface`); its pin drags over the mesh (`surfaceAt`).
 */
import type { LonLat } from 'isard';
import { IsardMapView, type IsardMapViewHandle, type IsardObject, type MapLayer } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [7.7505, 48.5817],
  zoom: 17,
  pitch: 60,
  bearing: 70,
  preset: 'ign-ortho-3d',
  // 3D Tiles at once: the engine that draws them from the start, not after the one without them
  tiles3d: true,
};

const LAYERS: MapLayer[] = [
  {
    id: 'mesh',
    type: 'tiles3d',
    url: 'https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT/EMS_PM2022/tileset.json',
    // Coarser than the Lille example's: a heavy mesh, drawn six times more from each observer
    maxScreenSpaceError: 16,
  },
];

/** A new observer's settings: 1 m above what it stands on, looking one way as a camera */
const DEFAULTS = { height: 1, range: 400, direction: 60, tilt: 0, fov: 90, verticalFov: 120, opacity: 0.7 };

/** An observer: its pin, where it stands, the metres above the relief of the surface under it, its settings */
type Observer = typeof DEFAULTS & { pin: IsardObject; position: LonLat; base: number };

const isLonLat = (value: unknown): value is LonLat =>
  Array.isArray(value) && typeof value[0] === 'number' && typeof value[1] === 'number';

/** Where a pin's drag event says it is */
const lonLatOf = (event: unknown): LonLat | undefined =>
  typeof event === 'object' && event !== null && 'lonLat' in event && isLonLat(event.lonLat) ? event.lonLat : undefined;

/** The observers to the map, each pin raised to the eye on what it stands on */
const show = (view: IsardMapViewHandle, observers: readonly Observer[]) => {
  observers.forEach((o) => {
    o.pin.setHeight(o.base + o.height, o.base);
  });
  view.api.setViewshed(observers.map(({ pin: _pin, base, ...o }) => ({ ...o, height: base + o.height })));
};

/** An observer at a place, `standing` metres above the relief, its pin dragged over the mesh */
const add = (view: IsardMapViewHandle, observers: Observer[], lonLat: LonLat, standing = 0) => {
  const pin = view.make('Marker', { draggable: true }).setLonLat(lonLat).addTo(view.api);
  const observer: Observer = { pin, position: lonLat, base: standing, ...DEFAULTS };

  observers.push(observer);
  // A pin dropped elsewhere: on the surface there
  pin.on('dragend', async (event: unknown) => {
    const at = lonLatOf(event);

    if (!at) return;

    const base = await view.valueOf(view.api.surfaceAt(at));

    observer.position = at;
    observer.base = typeof base === 'number' ? base : 0;
    show(view, observers);
  });
  show(view, observers);
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const observers = useRef<Observer[]>([]);

  // On the cathedral's square, looking along its front: the call waits for the map
  useEffect(() => {
    if (map.current) add(map.current, observers.current, [7.7499, 48.5816]);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        layers={LAYERS}
        // An observer where the tap meets the mesh, or the relief
        onClick={async ({ point, lonLat }) => {
          const view = map.current;

          if (!view) return;

          const hit = await view.pickSurface(point);

          if (hit) add(view, observers.current, hit.lonLat, hit.height);
          else if (lonLat) add(view, observers.current, lonLat);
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
AppRegistry.registerComponent('ViewshedMesh', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ViewshedMesh', { rootTag: root as unknown as RootTag, initialProps: {} });
