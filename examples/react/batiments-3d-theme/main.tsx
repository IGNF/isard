/**
 * Bâtiments 3D by an attribute in React: the IGN's buildings in 3D (3D Tiles) colored by their BD TOPO attributes, a
 * thematic map (the layer's `featureColor` prop: each building's color from its properties, a function kept from one
 * render to the next): by use, by height or by age, changed at run time. The buildings' heights are altitudes, hence
 * the relief.
 */
import { batiments3d } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { isTheme, THEMES, type ThemeName } from '../../shared/batiments-3d-theme.ts';
import { element } from '../../shared/page.ts';

// Outside the component: the same options at each render
const BUILDINGS = batiments3d();

/** The IGN's relief, made once: the map takes its options again when their object changes */
const TERRAIN = { model: 'ign' } as const;

const App = () => {
  const [theme, setTheme] = useState<ThemeName>('use');
  const chosen = THEMES[theme];

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3322, 48.8705]}
        zoom={16.6}
        pitch={55}
        bearing={-20}
        basemap="ign-plan-grey"
        terrain={TERRAIN}
      >
        <Layer type="tiles3d" {...BUILDINGS} featureColor={chosen.color} />
      </IsardMap>
      <div className="panel">
        <h1>Bâtiments 3D by an attribute</h1>
        <p>The IGN's buildings in 3D, each colored by its BD TOPO attributes.</p>
        <p>
          <select
            aria-label="The buildings colored by"
            value={theme}
            onChange={(event) => {
              if (isTheme(event.target.value)) setTheme(event.target.value);
            }}
          >
            {Object.entries(THEMES).map(([name, { label }]) => (
              <option key={name} value={name}>
                By {label.toLowerCase()}
              </option>
            ))}
          </select>
        </p>
        <p className="legend">
          {chosen.legend.map(([label, swatch]) => (
            <span key={label}>
              <i style={{ background: swatch }} />
              {label}
            </span>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
