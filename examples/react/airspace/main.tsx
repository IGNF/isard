/**
 * Airspace volumes over Grenoble in React (#265): areas between a floor and a ceiling (`<Layer type="volumes">`),
 * each above the relief or the sea, translucent, hidden by the mountains before them: a control zone, a terminal area
 * to FL 115, a restricted area round a summit, a low-flying corridor up the Grésivaudan. A radar's range rings; a
 * flight in space tested against the volumes (the layer's `along`, once the map is idle); the volume under the
 * pointer picked (`useMapEvent`). The areas are made up, not the published airspace.
 */
import { rangeRings, type VolumeLayer } from 'isard';
import { IsardMap, Layer, useMapEvent } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  AIRSPACE,
  type Airspace,
  CAMERA,
  describe,
  FLIGHT,
  FLIGHT_LINE,
  LABEL,
  RADAR,
  RADII,
  VOLUME_STYLE,
} from '../../shared/airspace.ts';
import { element } from '../../shared/page.ts';

const { rings, labels } = rangeRings(RADAR, RADII);
const DASH: [number, number] = [3, 2];
const TERRAIN = { model: 'ign' } as const;
const name = (p: Airspace) => p.name;
const ringLabel = (p: { label: string }) => p.label;

/** The volumes, the one under the pointer told to `onHover` */
const Volumes = ({
  volumes,
  onHover,
}: {
  volumes: React.RefObject<VolumeLayer<Airspace> | undefined>;
  onHover: (text: string) => void;
}) => {
  useMapEvent('hoverfeature', ({ hit }) => {
    const layer = volumes.current;
    const feature = layer && hit?.layer === layer ? layer.featureAt(hit.index) : undefined;

    onHover(feature ? describe(feature.properties) : 'Point at a volume');
  });

  return <Layer ref={volumes} type="volumes" data={AIRSPACE} {...VOLUME_STYLE} />;
};

const App = () => {
  const volumes = useRef<VolumeLayer<Airspace>>(undefined);
  const [hovered, setHovered] = useState('Point at a volume');
  const [crossings, setCrossings] = useState<string[]>([]);

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        terrain={TERRAIN}
        projection="mercator"
        onLoad={async (map) => {
          // The stretches of the flight in each volume, once the relief is there
          await map.whenIdle();

          const layer = volumes.current;

          setCrossings(
            (layer?.along(FLIGHT) ?? []).map(
              ({ feature, from, to }) =>
                `${layer?.featureAt(feature)?.properties.name}: points ${from + 1} to ${to + 1}`,
            ),
          );
        }}
      >
        <Volumes volumes={volumes} onHover={setHovered} />
        <Layer type="symbols" data={AIRSPACE} text={name} {...LABEL} />
        <Layer type="lines" data={rings} color="#fff" width={1.5} dash={DASH} />
        <Layer type="symbols" data={labels} text={ringLabel} {...LABEL} size={11} />
        <Layer type="lines" data={FLIGHT_LINE} color="#fff" width={3} altitudeReference="sea" />
      </IsardMap>
      <div className="panel">
        <h1>Airspace volumes</h1>
        <p>
          Areas between a floor and a ceiling over Grenoble, above the relief or the sea (made up for the example): a
          control zone, a terminal area to FL 115, a restricted area, a low-flying corridor. A radar's range rings; a
          flight in white.
        </p>
        <p>{hovered}</p>
        <p>The flight crosses:</p>
        <ul>
          {crossings.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
