/**
 * A drone's video in React: a video thrown onto the ground from the camera each frame was taken from, as its KLV
 * metadata says (MISB ST 0601), `addVideo` with `klv` once the map is there, the camera following the video's time;
 * Esri's sample video for Full Motion Video, a truck followed on the Interstate 25 south of Cheyenne (Wyoming), over
 * the NAIP's aerial photography and the Terrain Tiles' relief; the map following the frame's center (`chase`, in an
 * effect while the box is ticked), the video shown in the panel too.
 */
import type { GeoMap, KlvFrame, Video } from 'isard';
import { IsardMap } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, chase, IMAGERY, KLV, VIDEO } from '../../shared/drone-video.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const frame = useRef<HTMLDivElement>(null);
  const [flight, setFlight] = useState<{ map: GeoMap; video: Video }>();
  const [follow, setFollow] = useState(true);

  // The imagery and the video once the map is there, the video's element shown in the panel
  const fly = (map: GeoMap) => {
    map.addRaster(IMAGERY);

    const video = map.addVideo({ video: VIDEO, klv: KLV });

    frame.current?.append(video.element);
    setFlight({ map, video });
  };

  // Each frame of the page, while following: the map on the frame's center, as the drone looks at it
  useEffect(() => {
    if (!flight || !follow) return;

    let request = 0;
    // The packets, asked of the engine until it has read them, then kept
    let packets: readonly KlvFrame[] | undefined;
    const track = () => {
      packets ??= flight.video.getPackets();

      const view = chase(packets ?? [], flight.video.element.currentTime);

      if (view) flight.map.setCamera(view);
      request = requestAnimationFrame(track);
    };

    track();

    return () => cancelAnimationFrame(request);
  }, [flight, follow]);

  return (
    <>
      <IsardMap id="map" {...CAMERA} terrain={{}} projection="mercator" onLoad={fly} />
      <div className="panel">
        <h1>A drone's video</h1>
        <p>A drone's video thrown onto the ground from the camera of each frame, as its KLV metadata says.</p>
        <label>
          <input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} /> Follow the frame
        </label>
        <div id="frame" ref={frame} />
        <p className="credit">Video: Esri's sample for Full Motion Video (ArcGIS Online).</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
