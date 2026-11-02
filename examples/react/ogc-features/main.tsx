/**
 * OGC API - Features in React: the vineyards of Rhineland-Palatinate from an OGC API - Features service (ldproxy's
 * demonstration), the wine region chosen asking for its vineyards only, filtered by the server (a CQL2 filter):
 * `useSource(ogcFeatures(…))`, loaded again when the region changes (the source's key), drawn as fills and outlines.
 */
import { IsardMap, Layer, ogcFeatures, useSource } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { COLLECTION, REGIONS, VINEYARDS, WINE } from '../../shared/ogcapi.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [region, setRegion] = useState(REGIONS[0] ?? 'Mosel');
  const vineyards = useSource(ogcFeatures(VINEYARDS, COLLECTION, { filter: `region = '${region}'` }));

  return (
    <>
      <IsardMap id="map" center={[7.45, 49.85]} zoom={8.2} basemap="osm-positron" projection="mercator">
        {vineyards && <Layer type="fills" data={vineyards} color={WINE} opacity={0.45} />}
        {vineyards && <Layer type="lines" data={vineyards} color={WINE} width={1} />}
      </IsardMap>
      <div className="panel">
        <h1>OGC API - Features</h1>
        <p>
          The vineyards of Rhineland-Palatinate from an OGC API - Features service, a wine region's only (a CQL2
          filter).
        </p>
        <p>
          <select value={region} onChange={(event) => setRegion(event.target.value)}>
            {REGIONS.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </p>
        <p className="note">
          {vineyards ? `${vineyards.features.length} vineyards in ${region}.` : 'Asking the service…'}
        </p>
        <p className="credit">
          Vineyards: Landwirtschaftskammer Rheinland-Pfalz, served by ldproxy's demonstration (interactive instruments).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
