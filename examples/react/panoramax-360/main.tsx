/**
 * Panoramax 360° in React: a walk in the 360° photos of Panoramax along the Louvre, each projected onto the city of
 * OpenFreeMap's Liberty style around (`<VectorTiles>`). The panoramas have no component: a child of the map reads the
 * sequence around its first photo (`panoramaxSequence(…, { around })`) and adds them (`useMap`); the panel follows the
 * photo walked in.
 */
import {
  OPENFREEMAP_STYLES,
  type Panoramas,
  type PanoramaxPicture,
  panoramaxPanoramas,
  panoramaxSequence,
} from 'isard';
import { Geometry, IsardMap, Labels, Trees, useMap, useMapEvent, VectorTiles } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** A survey car's 360° photos of 8 May 2025, and the one the walk starts at: rue de Rivoli, by the Louvre */
const SEQUENCE = '9fe7f3ab-14e3-4174-8731-b06e31d9577b';
const START = 'b0b8a672-d1a8-4625-9ae3-7a104bb98b2d';

/** The buildings the photos are projected onto, solid */
const SOLID = { 'building-3d': { 'fill-extrusion-opacity': 1 } };

/** The photos walked in: the panoramas, their pictures by id */
interface Walk {
  panoramas: Panoramas;
  pictures: Map<string, PanoramaxPicture>;
}

/** Reads the sequence around its first photo, adds its panoramas to the map around and walks in; ignored if
 * unmounted before they load */
const Sequence = ({ onWalk }: { onWalk: (walk: Walk) => void }) => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const state = { gone: false, walk: undefined as Walk | undefined };

    (async () => {
      const pictures = await panoramaxSequence(SEQUENCE, { around: START, max: 600 });
      const panoramas = await map.addPanoramas({ photos: panoramaxPanoramas(pictures), backgroundDistance: 300 });

      if (state.gone) return;
      state.walk = { panoramas, pictures: new Map(pictures.map((p) => [p.id, p])) };
      await panoramas.enter({
        index: Math.max(
          0,
          panoramas.list.findIndex((p) => p.id === START),
        ),
      });
      onWalk(state.walk);
    })().catch(console.error);

    return () => {
      state.gone = true;
      state.walk?.panoramas.exit();
      state.walk?.panoramas.hide();
    };
  }, [map, onWalk]);

  return null;
};

/** The photo walked in, as the wheel, the keys or a click change it (the view moves) */
const Follow = ({ walk, onIndex }: { walk: Walk | undefined; onIndex: (index: number | undefined) => void }) => {
  useMapEvent('move', () => onIndex(walk?.panoramas.current?.index));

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
  const pano = walk?.panoramas.current;
  const picture = pano && walk.pictures.get(String(pano.id));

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
      {picture && (
        <>
          <img src={picture.images.thumbnail} alt="" />
          <p className="credit">
            {[
              `${(index ?? pano.index) + 1} of ${walk.panoramas.list.length}`,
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
