/**
 * A section box in React: the KIT's FZK-Haus, a house of two storeys under a gabled roof, its IFC file read by a models
 * `<Layer>` (`format="ifc"`) and set on its plot in Karlsruhe (its `IfcSite`'s latitude, longitude and true north), cut
 * by a `<ClipVolume>`: a box, a cylinder or a prism on a polygon. What lies inside it is cut, all around it stays, or what
 * lies outside it, as a BIM viewer's section box; the walls' sections filled. Its handles size and move it, the volume
 * kept in a state (`onChange`). Standing inside (`setFirstPerson`), the eye looks all around, up to the sky. Orthographic
 * (`orthographic`): the cut seen through parallel rays, as a plan or an elevation.
 */
import type { IfcPlace, LonLat, ModelLayer, ClipVolume as Volume } from 'isard';
import { ClipVolume, IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const HOUSE = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/AC20-FZK-Haus.ifc';

/** A position `east` and `north` metres from another */
const offset = ([lon, lat]: LonLat, east: number, north: number): LonLat => [
  lon + east / (111320 * Math.cos((lat * Math.PI) / 180)),
  lat + north / 110574,
];

/** The house's middle: 11.9 m east and 1.75 m north of the file's origin, at a corner of its plot */
const middleOf = (place: IfcPlace): LonLat => offset(place.lonLat, 11.9, 1.75);

/**
 * A volume of each shape over the house, from 1.2 m above its ground floor to over its roof: a plan's cut. A box along
 * its walls, a cylinder around it, a five-sided plot
 */
const volumeOf = (place: IfcPlace, shape: Volume['shape'], cut: 'inside' | 'outside'): Volume => {
  const middle = middleOf(place);
  const common = { altitude: 1.2, height: 7, cut, handles: true };

  if (shape === 'cylinder') return { shape, position: middle, radius: 8, ...common };
  if (shape === 'polygon') {
    const polygon = Array.from({ length: 5 }, (_, k) =>
      offset(middle, 9 * Math.sin((2 * Math.PI * k) / 5), 9 * Math.cos((2 * Math.PI * k) / 5)),
    );

    return { shape, polygon, ...common };
  }

  return { shape, position: middle, width: 14, length: 12, heading: place.heading, ...common };
};

/** A volume's size in words */
const sizeOf = (volume: Volume): string => {
  const high = `${volume.height.toFixed(1)} m high`;

  if (volume.shape === 'box') return `${volume.width.toFixed(1)} × ${volume.length.toFixed(1)} m, ${high}`;
  if (volume.shape === 'cylinder') return `radius ${volume.radius.toFixed(1)} m, ${high}`;

  return `${volume.polygon.length} vertices, ${high}`;
};

const SHAPES: [Volume['shape'], string][] = [
  ['box', 'Box'],
  ['cylinder', 'Cylinder'],
  ['polygon', 'Polygon'],
];

/** Standing inside: while `picking`, a click puts the eye there, `height` metres up, a drag turning it all around, up to
 * the sky; `standing` false, back to turning around the map */
const Eye = ({
  picking,
  standing,
  height,
  onStood,
}: {
  picking: boolean;
  standing: boolean;
  height: number;
  onStood: () => void;
}) => {
  const map = useMap();

  useMapEvent('click', ({ lonLat }) => {
    if (!picking || !lonLat || !map) return;
    map.setFirstPerson({ lonLat, height, bearing: map.getCamera().bearing });
    onStood();
  });
  useEffect(() => {
    if (!standing && map?.getFirstPerson()) map.setFirstPerson(undefined);
  }, [map, standing]);

  return null;
};

/** The house read in a worker, on its plot by its site, on the ground; its place told once it is read */
const House = ({ onPlace }: { onPlace: (place: IfcPlace) => void }) => {
  const layer = useRef<ModelLayer>(undefined);
  const told = useRef(false);

  useMapEvent('idle', () => {
    const place = layer.current?.getIfc()?.place;

    if (!place || told.current) return;
    told.current = true;
    onPlace(place);
  });

  return (
    <Layer
      type="models"
      url={HOUSE}
      format="ifc"
      onLayer={(created) => {
        layer.current = created;
      }}
    />
  );
};

const App = () => {
  const [place, setPlace] = useState<IfcPlace>();
  const [eye, setEye] = useState<'map' | 'picking' | 'standing'>('map');
  const [volume, setVolume] = useState<Volume>();
  const [on, setOn] = useState(true);
  const [orthographic, setOrthographic] = useState(false);

  const cut = (side: 'inside' | 'outside') => {
    setVolume((v) => v && { ...v, cut: side });
    setOn(true);
  };
  const shaped = (shape: Volume['shape']) => {
    if (place) setVolume(volumeOf(place, shape, volume?.cut ?? 'inside'));
    setOn(true);
  };

  return (
    <>
      <IsardMap
        id="map"
        center={[8.43668, 49.10044]}
        zoom={20.8}
        pitch={55}
        bearing={20}
        maxPitch={85}
        basemap="osm-liberty"
        orthographic={orthographic}
      >
        <House
          onPlace={(placed) => {
            setPlace(placed);
            setVolume(volumeOf(placed, 'box', 'inside'));
          }}
        />
        {on && volume && <ClipVolume {...volume} onChange={setVolume} />}
        <Eye
          picking={eye === 'picking'}
          standing={eye === 'standing'}
          // 1.6 m above the ground floor
          height={1.6}
          onStood={() => setEye('standing')}
        />
      </IsardMap>
      <div className="panel">
        <h1>A section box</h1>
        <p>
          The KIT's FZK-Haus, two storeys under a gabled roof, cut by a box, a cylinder or a prism on a polygon: what
          lies inside it, all around it staying, or what lies outside it, as a BIM viewer's section box. The walls and
          slabs cut are filled. Drag a disc on a face, the rim or a vertex to size it, the one at its middle to move it.
          Stand inside to look all around, up to the sky; orthographic, the cut without vanishing lines.
        </p>
        <div className="buttons">
          {SHAPES.map(([shape, label]) => (
            <button
              key={shape}
              type="button"
              className={volume?.shape === shape ? 'on' : ''}
              onClick={() => shaped(shape)}
            >
              {label}
            </button>
          ))}
        </div>
        <div className="buttons">
          <button type="button" className={on && volume?.cut === 'inside' ? 'on' : ''} onClick={() => cut('inside')}>
            Cut inside
          </button>
          <button type="button" className={on && volume?.cut === 'outside' ? 'on' : ''} onClick={() => cut('outside')}>
            Keep inside
          </button>
          <button type="button" className={on ? '' : 'on'} onClick={() => setOn(false)}>
            Off
          </button>
        </div>
        <div className="buttons">
          <button type="button" onClick={() => setEye(eye === 'map' ? 'picking' : 'map')}>
            {{ map: 'Stand inside', picking: 'Click where to stand', standing: 'Back to the map' }[eye]}
          </button>
          <button type="button" className={orthographic ? 'on' : ''} onClick={() => setOrthographic(!orthographic)}>
            Orthographic
          </button>
        </div>
        <p className="credit">{volume && sizeOf(volume)}</p>
        <p className="credit">
          AC20-FZK-Haus: Karlsruhe Institute of Technology (KIT), Institute for Automation and Applied Informatics. Read
          by web-ifc (ThatOpen, MPL-2.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
