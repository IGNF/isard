/**
 * OGC API - Features in React: the municipalities of a district of North Rhine-Westphalia from an OGC API - Features
 * service (the Land's cadastre, Geobasis NRW), the district chosen asking for its municipalities only, filtered by the
 * server (a CQL2 filter): `useSource(ogcFeatures(…))`, loaded again when the district changes (the source's key),
 * drawn as fills and outlines.
 */
import { IsardMap, Layer, ogcFeatures, useSource } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { COLLECTION, DISTRICTS, MUNICIPALITY_COLOR, municipalitiesOf, NRW, NRW_CADASTRE } from '../../shared/ogcapi.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [district, setDistrict] = useState(DISTRICTS[0] ?? 'Hochsauerlandkreis');
  const municipalities = useSource(ogcFeatures(NRW_CADASTRE, COLLECTION, { filter: municipalitiesOf(district) }));

  return (
    <>
      <IsardMap id="map" {...NRW} basemap="osm-positron" projection="mercator">
        {municipalities && <Layer type="fills" data={municipalities} color={MUNICIPALITY_COLOR} opacity={0.45} />}
        {municipalities && <Layer type="lines" data={municipalities} color={MUNICIPALITY_COLOR} width={1} />}
      </IsardMap>
      <div className="panel">
        <h1>OGC API - Features</h1>
        <p>
          The municipalities of a district of North Rhine-Westphalia from an OGC API - Features service, the district's
          only (a CQL2 filter).
        </p>
        <p>
          <select value={district} onChange={(event) => setDistrict(event.target.value)}>
            {DISTRICTS.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </p>
        <p className="note">
          {municipalities ? `${municipalities.features.length} municipalities in ${district}.` : 'Asking the service…'}
        </p>
        <p className="credit">
          Cadastre: Geobasis NRW, Bezirksregierung Köln (dl-de/zero-2-0), served as OGC APIs by the Land.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
