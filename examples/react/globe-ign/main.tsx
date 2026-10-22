/**
 * Globe IGN in React: the IGN's data on the globe, as iTowns' globe examples show it. The orthophotos over the relief
 * (RGE ALTI), PLAN IGN's vector tiles drawn over them without their land fills and their labels (a small component:
 * vector tiles have no `<Layer>`), the BD TOPO buildings around the centre raised to their height (`<Layer>`); the
 * scale, minimap, navigation and search as `<Control>`.
 */
import {
  type BdTopoBuilding,
  bdtopoBuildings,
  type ExtrusionOptions,
  MinimapControl,
  NavigationControl,
  PLAN_STYLES,
  ScaleControl,
  SearchControl,
  type StyleLayer,
} from 'isard';
import { Control, IsardMap, Layer, useMap } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

/** PLAN IGN over the orthophotos and its labels */
const PlanOverOrtho = () => {
  const map = useMap();

  // Its layers drawn once the map is there; its tiles freed when unmounted
  useEffect(() => {
    if (!map) return;

    const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

    plan.raster({ layers: overOrtho });
    plan.labels({ layers: overOrtho });

    return () => {
      plan.destroy();
    };
  }, [map]);

  return null;
};

const App = () => {
  const [buildings, setBuildings] = useState<ExtrusionOptions<BdTopoBuilding>>();
  const controls = useMemo(
    () => ({
      search: new SearchControl(),
      navigation: new NavigationControl({ visualizePitch: true }),
      scale: new ScaleControl(),
      minimap: new MinimapControl(),
    }),
    [],
  );

  // The buildings around the centre, fetched once (BD TOPO, the Géoplateforme's WFS)
  useEffect(() => {
    bdtopoBuildings([2.338, 48.849, 2.365, 48.864], { defaultHeight: 8 }).then(setBuildings, console.error);
  }, []);

  return (
    <>
      <IsardMap id="map" center={[2.351323, 48.856712]} zoom={15.5} pitch={45} preset="ign-ortho-3d">
        <PlanOverOrtho />
        {buildings && <Layer type="extrusions" {...buildings} />}
        <Control control={controls.search} position="top-right" />
        <Control control={controls.navigation} position="top-right" />
        <Control control={controls.scale} position="bottom-left" />
        <Control control={controls.minimap} position="bottom-right" />
      </IsardMap>
      <div className="panel">
        <h1>Globe IGN</h1>
        <p>
          The IGN's orthophotos over its relief, PLAN IGN's vector tiles over them (its roads, water and labels), the BD
          TOPO buildings in 3D; a scale, a minimap, the navigation buttons and a search of the Géoplateforme's places.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
