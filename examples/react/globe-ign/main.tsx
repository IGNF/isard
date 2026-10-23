/**
 * Globe IGN in React: the IGN's data on the globe. The orthophotos over the relief (RGE ALTI), PLAN IGN's vector tiles
 * drawn over them as geometry (`vectors()`, sharp at any zoom and pitch) without their land fills, their buildings raised to their height
 * wherever the map goes and their labels (a small component: vector tiles have no `<Layer>`); the scale, minimap,
 * navigation and search as `<Control>`.
 */
import { MinimapControl, NavigationControl, PLAN_STYLES, ScaleControl, SearchControl, type StyleLayer } from 'isard';
import { Control, IsardMap, useMap } from 'isard/react';
import { useEffect, useMemo } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

/** PLAN IGN over the orthophotos: its roads and water, its buildings and its labels */
const PlanOverOrtho = () => {
  const map = useMap();

  // Its layers drawn once the map is there; its tiles freed when unmounted
  useEffect(() => {
    if (!map) return;

    const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

    plan.vectors({ layers: overOrtho });
    // The buildings of the same tiles (bati_surf), at their height, under the labels
    plan.extrusions<{ hauteur?: number }>({
      height: (p) => p.hauteur ?? 0,
      // The buildings: their surfaces without a height (cemeteries, sports grounds) left flat out
      filter: (p) => (p.hauteur ?? 0) > 0,
      color: '#e4e1d8',
    });
    plan.labels({ layers: overOrtho });

    return () => {
      plan.destroy();
    };
  }, [map]);

  return null;
};

const App = () => {
  const controls = useMemo(
    () => ({
      search: new SearchControl(),
      navigation: new NavigationControl({ visualizePitch: true }),
      scale: new ScaleControl(),
      minimap: new MinimapControl(),
    }),
    [],
  );

  return (
    <>
      <IsardMap id="map" center={[2.351323, 48.856712]} zoom={15.5} pitch={45} preset="ign-ortho-3d">
        <PlanOverOrtho />
        <Control control={controls.search} position="top-right" />
        <Control control={controls.navigation} position="top-right" />
        <Control control={controls.scale} position="bottom-left" />
        <Control control={controls.minimap} position="bottom-right" />
      </IsardMap>
      <div className="panel">
        <h1>Globe IGN</h1>
        <p>
          The IGN's orthophotos over its relief, PLAN IGN's vector tiles over them: its roads, water, labels and its
          buildings in 3D, wherever you go; a scale, a minimap, the navigation buttons and a search of the
          Géoplateforme's places.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
