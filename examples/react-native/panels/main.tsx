/**
 * 3D panels in a React Native app: elements of the map's page standing in 3D (`Panel`, any element: a video, an
 * iframe, a page): a photo 40 metres wide on the forecourt of the Sacré-Cœur and a sign below it, both facing the
 * camera's first view; markers raised 30 and 60 metres above the ground, their stems down to it (`Marker`'s `height`),
 * through isard's API from the app (the view's `make`). Placed after each frame by a CSS 3D transform from the camera.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const PHOTO =
  'https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-300-00001_0000482.jpg';

const OPTIONS = {
  center: [2.3431, 48.8858],
  zoom: 17.2,
  pitch: 62,
  bearing: 160,
  basemap: 'ign-plan-grey-vector',
  terrain: { model: 'ign' },
  projection: 'mercator',
};

/** An element made in the map's page: its CSS and its properties (`src`, `textContent`…) */
const element = (tag: string, style: string, properties: Record<string, string>) =>
  js(`Object.assign(document.createElement(${JSON.stringify(tag)}), ${JSON.stringify({ ...properties, style })})`);

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The panels and markers made by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // Any element stands in 3D: a video, an iframe, a page; here a photo of a street of Paris
    const screen = element(
      'img',
      'display: block; width: 480px; height: 270px; object-fit: cover; border: 6px solid #1d2433; background: #000',
      { src: PHOTO, alt: 'A street of Paris' },
    );

    view
      .make('Panel', { element: screen, width: 40, heading: 340, height: 4 })
      .setLonLat([2.3431, 48.8861])
      .addTo(view.api);

    const sign = element(
      'div',
      'width: 320px; height: 120px; display: flex; align-items: center; justify-content: center; background: #1c7ed6;' +
        ' color: #fff; font: 600 30px system-ui, sans-serif; border: 4px solid #fff',
      { textContent: 'Square Louise-Michel' },
    );

    view
      .make('Panel', { element: sign, width: 30, heading: 340, height: 2 })
      .setLonLat([2.3433, 48.8848])
      .addTo(view.api);

    [
      { lonLat: [2.3418, 48.8859], height: 30 },
      { lonLat: [2.3446, 48.8857], height: 60 },
    ].forEach(({ lonLat, height }) => {
      view.make('Marker', { height }).setLonLat(lonLat).addTo(view.api);
    });
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Panels', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Panels', { rootTag: root as unknown as RootTag, initialProps: {} });
