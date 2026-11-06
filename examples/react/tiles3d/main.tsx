/**
 * 3D Tiles in React: the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, open data) over the IGN
 * orthophoto, or the tileset of any URL (the form, or `?url=` in the page's address): a layer for each, framed once its
 * root is read (`bounds`, `fitBounds`).
 */
import type { Tiles3dLayer } from 'isard';
import { IsardMap, Layer, useMap } from 'isard/react';
import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const LILLE = 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json';

/** Frames `layer` once its root is read; `onFailure` when it cannot be */
const Framed = ({ layer, onFailure }: { layer: Tiles3dLayer | undefined; onFailure: () => void }) => {
  const map = useMap();

  useEffect(() => {
    if (!map || !layer) return;
    let current = true;

    layer
      .bounds({ timeout: 20_000 })
      .then((box) => {
        if (current) map.fitBounds(box, { pitch: 55, fly: true });
      })
      .catch(() => {
        if (current) onFailure();
      });

    return () => {
      current = false;
    };
  }, [map, layer, onFailure]);

  return null;
};

const App = () => {
  const given = new URLSearchParams(location.search).get('url');
  const [url, setUrl] = useState(given ?? LILLE);
  // Lille's at first not framed, the camera already on it
  const [framed, setFramed] = useState(given !== null);
  const [layer, setLayer] = useState<Tiles3dLayer>();
  const [stats, setStats] = useState('…');
  const [failed, setFailed] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const fail = useCallback(() => setFailed(true), []);

  // The URL of the form in place of the one shown, kept in the page's address
  const submit = (event: FormEvent) => {
    const typed = field.current?.value.trim() ?? '';
    const address = new URL(location.href);

    event.preventDefault();
    if (typed) address.searchParams.set('url', typed);
    else address.searchParams.delete('url');
    history.replaceState(null, '', address);
    setFailed(false);
    setLayer(undefined);
    setFramed(true);
    setUrl(typed || LILLE);
  };

  return (
    <>
      <IsardMap
        id="map"
        center={[3.0635, 50.6366]}
        zoom={17}
        pitch={55}
        bearing={30}
        basemap="ign-ortho"
        projection="mercator"
        onRender={() => {
          const s = layer?.stats();

          if (s) setStats(`${s.drawn} tiles drawn, ${s.inFlight} loading, ${s.gpuMb.toFixed(0)} MB on the GPU`);
        }}
      >
        <Layer key={url} type="tiles3d" url={url} maxScreenSpaceError={8} onLayer={setLayer} />
        {framed && <Framed layer={layer} onFailure={fail} />}
      </IsardMap>
      <div className="panel">
        <h1>3D Tiles</h1>
        <p>The photomesh of the Métropole Européenne de Lille (2020, 5 cm, open data), streamed as 3D Tiles.</p>
        <form className="account" onSubmit={submit}>
          <input
            ref={field}
            type="url"
            defaultValue={url === LILLE ? '' : url}
            placeholder="Or a tileset.json of your own: its URL"
            aria-label="A tileset's URL"
          />
          <button type="submit">Show</button>
        </form>
        <p>
          <output>
            {failed ? 'The tileset could not be read: its URL, or its server not allowing this page (CORS)' : stats}
          </output>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
