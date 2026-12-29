/**
 * Panoramax 360° in React: a walk in the 360° photos of Panoramax along the Louvre, each projected onto the city of
 * OpenFreeMap's Liberty style around (`<VectorTiles>`). The sequence around its first photo read once (a `source` of
 * `panoramaxSequence(…, { around })`, `useSource`), its photos a `<Panoramas>` walked in from the first one; the panel
 * follows the photo walked in.
 */
import {
  OPENFREEMAP_STYLES,
  type Panoramas as PanoramasHandle,
  type PanoramaxPicture,
  panoramaxPanoramas,
  panoramaxSequence,
} from 'isard';
import { Geometry, IsardMap, Labels, Panoramas, source, Trees, useMapEvent, useSource, VectorTiles } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** A survey car's 360° photos of 8 May 2025, and the one the walk starts at: by the Louvre, place du Carrousel */
const SEQUENCE = '9fe7f3ab-14e3-4174-8731-b06e31d9577b';
const START = 'b0b8a672-d1a8-4625-9ae3-7a104bb98b2d';

/** The buildings the photos are projected onto, solid */
const SOLID = { 'building-3d': { 'fill-extrusion-opacity': 1 } };

/** The photos walked in: the panoramas, their pictures by id */
interface Walk {
  panoramas: PanoramasHandle;
  pictures: Map<string, PanoramaxPicture>;
}

/** The sequence's photos around its first one */
const SEQUENCE_PHOTOS = source(`panoramax:${SEQUENCE}`, () => panoramaxSequence(SEQUENCE, { around: START, max: 600 }));

/** The sequence read, its photos added as panoramas and walked in from the first one (`onWalk`) */
const Sequence = ({ onWalk }: { onWalk: (walk: Walk) => void }) => {
  const pictures = useSource(SEQUENCE_PHOTOS);
  const photos = useMemo(() => pictures && panoramaxPanoramas(pictures), [pictures]);
  const start = useMemo(() => ({ index: Math.max(0, pictures?.findIndex((p) => p.id === START) ?? 0) }), [pictures]);

  if (!pictures || !photos) return null;

  return (
    <Panoramas
      photos={photos}
      backgroundDistance={300}
      enter={start}
      onLoad={(panoramas) => onWalk({ panoramas, pictures: new Map(pictures.map((p) => [p.id, p])) })}
    />
  );
};

/** The photo walked in, as the wheel, the keys or a click change it (the view moves) */
const Follow = ({ walk, onIndex }: { walk: Walk | undefined; onIndex: (index: number) => void }) => {
  useMapEvent('move', () => {
    const shown = walk?.panoramas.current;

    // None for a moment as the street is left: the photo stays in the panel
    if (shown) onIndex(shown.index);
  });

  return null;
};

/** The photo walked in: when and by whom, its licence, where it stands in the walk; the buttons that walk */
const Panel = ({
  walk,
  index,
  onIndex,
}: {
  walk: Walk | undefined;
  index: number | undefined;
  onIndex: (index: number) => void;
}) => {
  const [walking, setWalking] = useState(true);
  const pano = index === undefined ? undefined : walk?.panoramas.list[index];
  const picture = pano && walk?.pictures.get(String(pano.id));

  const step = (by: number) => {
    if (!walk) return;

    const { panoramas } = walk;
    const next = ((panoramas.current?.index ?? 0) + by + panoramas.list.length) % panoramas.list.length;

    (walking ? panoramas.go(next) : panoramas.show(next)).then(() => onIndex(next), console.error);
  };
  const toggle = async () => {
    if (!walk) return;

    const at = walk.panoramas.current?.index ?? 0;

    setWalking(!walking);
    if (walking) {
      // Above the street, the photo still projected onto it
      walk.panoramas.exit();
      await walk.panoramas.show(at);
    } else await walk.panoramas.enter({ index: at });
  };

  return (
    <div className="panel">
      <h1>Panoramax 360°</h1>
      <p>
        A walk along the Seine and the Louvre in the 360° photos of Panoramax, each projected onto the city around. Drag
        to look around; the wheel, Z and S or the buttons to walk; <b>Leave</b> to see it from above.
      </p>
      {walk && pano && picture && (
        <>
          <img src={picture.images.thumbnail} alt="" />
          <p className="credit">
            {[
              `${pano.index + 1} of ${walk.panoramas.list.length}`,
              new Date(picture.date).toLocaleDateString('en-GB', { dateStyle: 'long' }),
              picture.producer,
              picture.license,
            ].join(' · ')}
          </p>
        </>
      )}
      <div className="buttons">
        <button type="button" onClick={() => step(-1)}>
          ◀ Back
        </button>
        <button type="button" onClick={() => step(1)}>
          Forward ▶
        </button>
        <button type="button" onClick={() => toggle().catch(console.error)}>
          {walking ? 'Leave' : 'Walk in'}
        </button>
      </div>
    </div>
  );
};

const App = () => {
  const [walk, setWalk] = useState<Walk>();
  const [index, setIndex] = useState<number>();

  return (
    <>
      <IsardMap id="map" center={[2.3337, 48.8609]} zoom={18} pitch={60} basemap="none">
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry roofs="generated" paint={SOLID} />
          <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
          <Labels />
        </VectorTiles>
        <Sequence onWalk={setWalk} />
        <Follow walk={walk} onIndex={setIndex} />
      </IsardMap>
      <Panel walk={walk} index={index} onIndex={setIndex} />
    </>
  );
};

createRoot(element('root')).render(<App />);
