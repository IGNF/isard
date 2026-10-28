/**
 * Panoramas in a React Native app: the oriented images of a vehicle's cameras (an immersive sample of Paris, rue
 * Servandoni) projected onto the scene around the panorama shown, the BD TOPO buildings raised to take them (a layer of
 * the view, read from the Géoplateforme's WFS by the app), through isard's API from the app (the view's `api`). The
 * map starts walking in, the eye at the cameras: the drag turns it, the wheel goes to the nearest panorama ahead (or
 * behind), a tap on the street to the one nearest to the point tapped, Z and S to the next and the previous ones.
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, prop } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const SAMPLE = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/immersive/exampleParis1';

const OPTIONS = { center: [2.3346, 48.8505], zoom: 18.6, pitch: 60, bearing: 176, preset: 'ign-3d' };

/** The features of a Géoplateforme WFS layer within `bbox` (west, south, east, north, degrees), as GeoJSON in
 * longitudes and latitudes */
const geoplateformeWfs = async (
  typeName: string,
  [west, south, east, north]: number[],
  count = 5000,
): Promise<unknown> => {
  const query = new URLSearchParams({
    SERVICE: 'WFS',
    VERSION: '2.0.0',
    REQUEST: 'GetFeature',
    TYPENAMES: typeName,
    OUTPUTFORMAT: 'application/json',
    SRSNAME: 'EPSG:4326',
    // WFS 2.0 in EPSG:4326: latitude first
    BBOX: `${south},${west},${north},${east},urn:ogc:def:crs:EPSG::4326`,
    COUNT: String(count),
  });
  const answer = await fetch(`https://data.geopf.fr/wfs/ows?${query}`);

  return answer.json();
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [layers, setLayers] = useState<MapLayer[]>([]);

  // The BD TOPO's buildings, raised to their height (10 m where it has none): the images projected onto their walls
  useEffect(() => {
    geoplateformeWfs('BDTOPO_V3:batiment', [2.331, 48.847, 2.338, 48.853]).then((buildings) =>
      setLayers([
        { id: 'buildings', type: 'extrusions', data: buildings, height: prop('hauteur', 10), color: '#e4e1d8' },
      ]),
    );
  }, []);

  // The panoramas made by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const panoramas = map.current?.api.addPanoramas({
      url: 'https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-{cameraId}-00001_0000{panoId}.jpg',
      orientationsUrl: `${SAMPLE}/panoramicsMetaDataParis.geojson`,
      calibrationUrl: `${SAMPLE}/cameraCalibration.json`,
      backgroundDistance: 1200,
    });

    // Straight in the street, at the first panorama
    panoramas?.enter({ index: 0 });
    // Above the street again, the first panorama still projected onto it: panoramas.exit(); panoramas.show(0)
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} layers={layers} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Panoramas', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Panoramas', { rootTag: root as unknown as RootTag, initialProps: {} });
