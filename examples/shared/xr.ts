/** The immersive example: the 3D vector map of Paris, entered in a headset (the city round you) or laid on a table */
import type { GeoMap, LonLat, MapXRSession, XROptions } from 'isard';

/** The Île de la Cité, tilted */
export const CAMERA = { center: [2.3488, 48.8534] as LonLat, zoom: 16, pitch: 60, bearing: -20 };

/** The sessions: in VR, standing on the parvis of Notre-Dame at 1:1; in AR, Paris on a table at 1:2000 */
export const SESSIONS: { mode: 'immersive-vr' | 'immersive-ar'; label: string; options: XROptions }[] = [
  { mode: 'immersive-vr', label: 'Enter VR', options: { center: [2.3478, 48.8533], heading: 95 } },
  { mode: 'immersive-ar', label: 'Enter AR', options: { scale: 2000, lift: 0.8 } },
];

/** Enters a session from a button's click (WebXR asks for a user's gesture), its label changed to leave it */
export const toggle = async (
  map: GeoMap,
  { mode, label, options }: (typeof SESSIONS)[number],
  running: { session?: MapXRSession | undefined },
  show: (text: string) => void,
): Promise<void> => {
  if (running.session) {
    await running.session.end();

    return;
  }

  const session = await map.enterXR(mode, options);

  running.session = session;
  show('Exit');
  void session.ended.then(() => {
    running.session = undefined;
    show(label);
  });
};
