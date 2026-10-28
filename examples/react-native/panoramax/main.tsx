/**
 * Panoramax in a React Native app: the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D,
 * through isard's API from the app (the view's `api` and `module`). Their sequences and photos drawn from Panoramax's
 * own style (`vectorTiles({ style: panoramaxStyle() })`) over the city of OpenFreeMap's Liberty style; a photo tapped
 * read from its STAC API (`panoramaxPicture`) and standing where it was taken, facing its way (`addPhoto`), the camera
 * above and behind it; when and by whom in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, ref } from 'isard-react-native';
import { useCallback, useEffect, useRef, useState } from 'react';
import { AppRegistry, Image, type RootTag, StyleSheet, Text, View } from 'react-native';

/** A flat photo taken from a survey car by the Place de l'Opéra, facing east */
const FIRST = 'c65dc14c-bb7f-40e2-9c2e-6a7dacbf40c6';

/** Panoramax's dots and lines thinner: its photos follow each other every few metres */
const SMALLER = {
  geovisio_pictures: { 'circle-radius': ['interpolate', ['linear'], ['zoom'], 15, 2, 18, 4, 21, 7] },
  geovisio_sequences: { 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 1, 16, 3, 20, 4] },
};

const OPTIONS = { center: [2.3336, 48.87], zoom: 17.6, pitch: 68, bearing: 40, basemap: 'none' };

/** A Panoramax photo, as `panoramaxPicture` gives it: what the app reads of it */
interface Picture {
  lonLat: [number, number];
  heading: number;
  projection: string;
  fov: number;
  date: string;
  producer: string;
  license: string;
  images: { sd: string; thumbnail: string };
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isPicture = (value: unknown): value is Picture =>
  isRecord(value) &&
  Array.isArray(value.lonLat) &&
  typeof value.heading === 'number' &&
  typeof value.projection === 'string' &&
  typeof value.fov === 'number' &&
  typeof value.date === 'string' &&
  typeof value.producer === 'string' &&
  typeof value.license === 'string' &&
  isRecord(value.images) &&
  typeof value.images.sd === 'string' &&
  typeof value.images.thumbnail === 'string';

/** The id of a photo's dot picked, if one is */
const pictureId = (hit: unknown): string | undefined => {
  const feature = isRecord(hit) ? hit.feature : undefined;

  if (!isRecord(feature) || feature.layer !== 'geovisio_pictures' || !isRecord(feature.properties)) return undefined;

  const { id } = feature.properties;

  return typeof id === 'string' && id !== '' ? id : undefined;
};

/** The point `metres` ahead of where a photo was taken, the way it looks */
const ahead = ({ lonLat: [lon, lat], heading }: Picture, metres: number): [number, number] => {
  const [north, east] = [metres * Math.cos((heading * Math.PI) / 180), metres * Math.sin((heading * Math.PI) / 180)];

  return [lon + east / (111320 * Math.cos((lat * Math.PI) / 180)), lat + north / 111320];
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const photos = useRef<IsardObject>(undefined);
  /** The photo's layer shown */
  const shown = useRef<IsardObject>(undefined);
  const [picture, setPicture] = useState<Picture>();

  /** A photo by its id standing where it was taken, in place of the one before, 15 metres ahead of its camera; seen
   * from above and behind it, looking its way */
  const show = useCallback(async (id: string) => {
    const view = map.current;

    if (!view) return;

    const known = await view.valueOf(view.module('isard').panoramaxPicture(id));

    if (!isPicture(known)) return;
    shown.current?.remove();
    shown.current = view.api.addPhoto({
      url: known.images.sd,
      lonLat: known.lonLat,
      heading: known.heading,
      projection: known.projection,
      fov: known.fov,
      distance: 15,
    });
    view.setCamera({ center: ahead(known, 25), zoom: 18.6, pitch: 70, bearing: known.heading });
    setPicture(known);
  }, []);

  // The city and Panoramax's photos drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const city = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    city.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
    city.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    city.labels();

    const layer = view.api.vectorTiles({ style: view.module('isard').panoramaxStyle() }).vectors();

    Object.entries(SMALLER).forEach(([id, paint]) => {
      Object.entries(paint).forEach(([name, value]) => {
        layer.setPaintProperty(id, name, value);
      });
    });
    photos.current = layer;
    // From there, the eye in the photo's place, the photo left of a line and the 3D map right of it:
    // api.setFirstPerson({ lonLat, height: 2, bearing: heading, fov }); api.setSwipe({ position, layers: [photo] })
    show(FIRST).catch(() => undefined);
  }, [show]);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // A photo's dot tapped: that photo
        onClick={async ({ point }) => {
          const view = map.current;

          if (!view || !photos.current) return;

          const id = pictureId(
            await view.valueOf(view.api.pickFeature(point, { layers: [photos.current], radius: 4 })),
          );

          if (id) await show(id);
        }}
      />
      <View style={styles.sheet}>
        {picture ? (
          <>
            <Image source={{ uri: picture.images.thumbnail }} style={styles.thumbnail} />
            <Text style={styles.credit}>
              {picture.date.slice(0, 10)} · {picture.producer} · {picture.license}
            </Text>
          </>
        ) : (
          <Text style={styles.title}>Tap a photo's dot</Text>
        )}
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
  thumbnail: { width: '100%', aspectRatio: 16 / 9, borderRadius: 8 },
  credit: { marginTop: 8, color: '#5b6475' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Panoramax', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Panoramax', { rootTag: root as unknown as RootTag, initialProps: {} });
