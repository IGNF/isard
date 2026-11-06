/**
 * A drone's video in React: an infrared video thrown onto the ground from the camera each frame was taken from, as
 * its KLV metadata says (MISB ST 0601), `addVideo` with `klv` once the map is there, the camera following the video's
 * time; over Sentinel-2's imagery and the Terrain Tiles' relief, the video shown in the panel too.
 */
import type { GeoMap } from 'isard';
import { IsardMap } from 'isard/react';
import { useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, IMAGERY, KLV, VIDEO } from '../../shared/drone-video.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const frame = useRef<HTMLDivElement>(null);

  // The imagery and the video once the map is there, the video's element shown in the panel
  const fly = (map: GeoMap) => {
    map.addRaster(IMAGERY);
    frame.current?.append(map.addVideo({ video: VIDEO, klv: KLV }).element);
  };

  return (
    <>
      <IsardMap id="map" {...CAMERA} terrain={{}} projection="mercator" onLoad={fly} />
      <div className="panel">
        <h1>A drone's video</h1>
        <p>An infrared video thrown onto the ground from the camera of each frame, as its KLV metadata says.</p>
        <div id="frame" ref={frame} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
