/**
 * Panoramax in React: the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D. The city and
 * Panoramax's sequences and photos as `<VectorGeometry>` (Panoramax's own style, its dots thinner by `paint`); a photo
 * clicked read from its STAC API (`panoramaxPicture`) and standing where it was taken (`map.addPhoto`, in an effect
 * that removes it); from there, the eye in its place, the photo left of the cursor and the 3D map right of it.
 */
import {
  type ModelLayer,
  OPENFREEMAP_STYLES,
  type PanoramaxPicture,
  panoramaxPhoto,
  panoramaxPicture,
  panoramaxStyle,
  type VectorLayer,
} from 'isard';
import { IsardMap, useMap, useMapEvent, VectorGeometry } from 'isard/react';
import { type RefObject, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** A flat photo taken from a survey car by the Place de l'Opéra, facing east */
const FIRST = 'c65dc14c-bb7f-40e2-9c2e-6a7dacbf40c6';

/** The buildings opaque */
const OPAQUE = { 'building-3d': { 'fill-extrusion-opacity': 1 } };

/** Panoramax's dots and lines thinner: its photos follow each other every few metres */
const SMALLER = {
  geovisio_pictures: { 'circle-radius': ['interpolate', ['linear'], ['zoom'], 15, 2, 18, 4, 21, 7] },
  geovisio_sequences: { 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 1, 16, 3, 20, 4] },
};

/** The point `metres` ahead of where a photo was taken, the way it looks */
const ahead = ({ lonLat: [lon, lat], heading }: PanoramaxPicture, metres: number): [number, number] => {
  const [north, east] = [metres * Math.cos((heading * Math.PI) / 180), metres * Math.sin((heading * Math.PI) / 180)];

  return [lon + east / (111320 * Math.cos((lat * Math.PI) / 180)), lat + north / 111320];
};

/** The trees of the style's parks and its labels, once the map is there; freed when unmounted */
const TreesAndLabels = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    // Hidden by the buildings of the <VectorGeometry> (another tiles of the same style)
    tiles.labels({ occluded: true });

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

/**
 * The photo standing where it was taken: seen from above and behind it, 15 metres ahead of its camera; or `there`,
 * the eye in its place looking through it, the photo 3 metres ahead (nothing between), left of the cursor
 */
const Photo = ({ picture, there }: { picture: PanoramaxPicture; there: boolean }) => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const state: { layer?: ModelLayer; gone: boolean } = { gone: false };
    const container = map.getContainer();
    const curtain = (x: number) => state.layer && map.setSwipe({ position: x, layers: [state.layer] });
    const move = (e: PointerEvent) => curtain(e.clientX - container.getBoundingClientRect().left);

    map
      .addPhoto({ ...panoramaxPhoto(picture), distance: there ? 3 : 15 })
      .then((layer) => {
        if (state.gone) {
          layer.remove();

          return;
        }
        state.layer = layer;
        if (there) curtain(container.clientWidth / 2);
      })
      .catch(console.error);
    if (there) {
      // Its field of view up and down: a flat photo's from its width's, a 360° photo's band of 80°
      const fov =
        picture.projection === 'flat'
          ? (2 * Math.atan(Math.tan((picture.fov * Math.PI) / 360) / picture.aspect) * 180) / Math.PI
          : 75;

      map.setFirstPerson({ lonLat: picture.lonLat, height: 2, bearing: picture.heading, fov });
      container.addEventListener('pointermove', move);
    } else {
      map.setFirstPerson(undefined);
      map.setCamera({ center: ahead(picture, 25), zoom: 18.6, pitch: 70, bearing: picture.heading });
    }

    return () => {
      state.gone = true;
      state.layer?.remove();
      map.setSwipe(undefined);
      container.removeEventListener('pointermove', move);
    };
  }, [map, picture, there]);

  return null;
};

/** A photo's dot clicked: its photo read (`onPicture`) */
const Clicks = ({
  photos,
  onPicture,
}: {
  photos: RefObject<VectorLayer | undefined>;
  onPicture: (id: string) => void;
}) => {
  const map = useMap();

  useMapEvent('click', ({ point }) => {
    const layer = photos.current;
    const feature = layer && map?.pickFeature(point, { layers: [layer], radius: 4 })?.feature;
    const id =
      feature && 'layer' in feature && feature.layer === 'geovisio_pictures' ? feature.properties?.id : undefined;

    if (typeof id === 'string') onPicture(id);
  });

  return null;
};

/** A photo read from Panoramax's API, given to `set` */
const readPicture = (id: string, set: (picture: PanoramaxPicture) => void) => {
  panoramaxPicture(id).then(set).catch(console.error);
};

const App = () => {
  const photos = useRef<VectorLayer>(undefined);
  const [picture, setPicture] = useState<PanoramaxPicture>();
  const [there, setThere] = useState(false);
  const read = (id: string | undefined) => id && readPicture(id, setPicture);

  useEffect(() => {
    readPicture(FIRST, setPicture);
  }, []);

  return (
    <>
      <IsardMap id="map" center={[2.3336, 48.87]} zoom={17.6} pitch={68} bearing={40} basemap="none">
        <VectorGeometry style={OPENFREEMAP_STYLES.liberty} roofs="generated" paint={OPAQUE} />
        <TreesAndLabels />
        <VectorGeometry ref={photos} style={panoramaxStyle()} paint={SMALLER} order={1} />
        <Clicks photos={photos} onPicture={read} />
        {picture && <Photo picture={picture} there={there} />}
      </IsardMap>
      <div className="panel">
        <h1>Panoramax</h1>
        <p>
          The open street-level photos of the IGN and OpenStreetMap France over Paris in 3D: their routes in orange, a
          photo at each dot (zoom in). Click one: it stands where it was taken, facing its way. <b>From there</b> puts
          you in its place, the photo left of the cursor and the 3D map right of it.
        </p>
        {picture && (
          <>
            <img src={picture.images.thumbnail} alt={`Panoramax ${picture.id}`} />
            <p className="credit">
              {new Date(picture.date).toLocaleDateString('en-GB', { dateStyle: 'long' })} · {picture.producer} ·{' '}
              {picture.license}
            </p>
            <div className="buttons">
              <button type="button" onClick={() => read(picture.previous)}>
                ◀ Before
              </button>
              <button type="button" onClick={() => read(picture.next)}>
                After ▶
              </button>
              <button type="button" className={there ? 'on' : ''} onClick={() => setThere(!there)}>
                From there
              </button>
            </div>
          </>
        )}
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
