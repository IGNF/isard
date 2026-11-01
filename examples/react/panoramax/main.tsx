/**
 * Panoramax in React: the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D. The city and
 * Panoramax's sequences and photos as `<VectorGeometry>` (Panoramax's own style, its dots thinner by `paint`); a photo
 * clicked read from its STAC API (`panoramaxPicture`, a `source`) and standing where it was taken (a `<Photo>`); from
 * there, the eye in its place (`<FirstPerson>`), the photo left of the line and the 3D map right of it (a `<Swipe>`: drag
 * the line).
 */
import {
  OPENFREEMAP_STYLES,
  type PanoramaxPicture,
  panoramaxPhoto,
  panoramaxPicture,
  panoramaxStyle,
  type VectorLayer,
} from 'isard';
import {
  FirstPerson,
  Geometry,
  IsardMap,
  Labels,
  Photo as PhotoLayer,
  Swipe,
  source,
  Trees,
  useMap,
  useMapEvent,
  useSource,
  VectorGeometry,
  VectorTiles,
} from 'isard/react';
import { type RefObject, useMemo, useRef, useState } from 'react';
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

/**
 * The photo standing where it was taken: seen from above and behind it, 15 metres ahead of its camera; or `there`,
 * the eye in its place looking through it (`<FirstPerson>`), the photo 3 metres ahead (nothing between), left of the
 * line at `x` (`<Swipe>`)
 */
const Photo = ({ picture, there, x }: { picture: PanoramaxPicture; there: boolean; x: number }) => {
  const photo = <PhotoLayer {...panoramaxPhoto(picture)} distance={there ? 3 : 15} />;

  if (!there) return photo;

  // Its field of view up and down: a flat photo's from its width's, a 360° photo's band of 80°
  const fov =
    picture.projection === 'flat'
      ? (2 * Math.atan(Math.tan((picture.fov * Math.PI) / 360) / picture.aspect) * 180) / Math.PI
      : 75;

  return (
    <>
      <FirstPerson lonLat={picture.lonLat} height={2} bearing={picture.heading} fov={fov} />
      <Swipe position={x}>{photo}</Swipe>
    </>
  );
};

/** The line between the photo and the 3D map, dragged (`onMove`: its x, CSS pixels from the map's left) */
const Line = ({ x, onMove }: { x: number; onMove: (x: number) => void }) => (
  <div
    id="line"
    style={{ left: `${x}px` }}
    onPointerDown={(e) => {
      e.currentTarget.setPointerCapture(e.pointerId);
      e.preventDefault();
    }}
    onPointerMove={(e) => {
      if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;

      const map = document.getElementById('map');
      const left = map?.getBoundingClientRect().left ?? 0;

      onMove(Math.max(0, Math.min(map?.clientWidth ?? 0, e.clientX - left)));
    }}
  />
);

/** A photo's dot clicked: its photo read (`onPicture`) */
const Clicks = ({
  photos,
  onPicture,
}: {
  photos: RefObject<VectorLayer | undefined>;
  onPicture: (id: string) => void;
}) => {
  const map = useMap();

  useMapEvent('click', async ({ point }) => {
    const layer = photos.current;
    const feature = layer && (await map?.pickFeature(point, { layers: [layer], radius: 4 }))?.feature;
    const id =
      feature && 'layer' in feature && feature.layer === 'geovisio_pictures' ? feature.properties?.id : undefined;

    if (typeof id === 'string') onPicture(id);
  });

  return null;
};

/** A photo read from Panoramax's API */
const pictureOf = (id: string) => source(`panoramax:${id}`, () => panoramaxPicture(id));

const App = () => {
  const photos = useRef<VectorLayer>(undefined);
  const [id, setId] = useState(FIRST);
  // The photo read again whenever another is chosen
  const picture = useSource(pictureOf(id));
  const [there, setThere] = useState(false);
  const [x, setX] = useState(() => window.innerWidth / 2);
  const read = (next: string | undefined) => next && setId(next);
  // From above, the camera behind the photo, set when the photo or the view changes
  const camera = useMemo(
    () =>
      picture && !there ? { center: ahead(picture, 25), zoom: 18.6, pitch: 70, bearing: picture.heading } : undefined,
    [picture, there],
  );

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3336, 48.87]}
        zoom={17.6}
        pitch={68}
        bearing={40}
        basemap="none"
        {...(camera && { camera })}
      >
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry roofs="generated" paint={OPAQUE} />
          <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
          <Labels />
        </VectorTiles>
        <VectorGeometry ref={photos} style={panoramaxStyle()} paint={SMALLER} order={1} />
        <Clicks photos={photos} onPicture={read} />
        {picture && <Photo picture={picture} there={there} x={x} />}
      </IsardMap>
      {there && <Line x={x} onMove={setX} />}
      <div className="panel">
        <h1>Panoramax</h1>
        <p>
          The open street-level photos of the IGN and OpenStreetMap France over Paris in 3D: their routes in orange, a
          photo at each dot (zoom in). Click one: it stands where it was taken, facing its way. <b>From there</b> puts
          you in its place, the photo left of the line and the 3D map right of it (drag the line).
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
