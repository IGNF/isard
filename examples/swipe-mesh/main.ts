/**
 * Swipe on a textured mesh: the photomeshes of the Eurométropole de Strasbourg (open data, 3D Tiles) of 2018 and of
 * 2022 around the cathedral, alone (no relief nor imagery), either side of a line. The 2018 mesh is shown left of the line only,
 * the 2022 one right of it only (`setSwipe`'s `other`): two meshes of the same place, never drawn over each other.
 * The line drags; the map turns and tilts under it.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';

const PHOTOMESHES = 'https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT';

const map = await GeoMap.create(element('map'), {
  center: [7.7505, 48.5817],
  zoom: 17,
  pitch: 60,
  bearing: 70,
  // The meshes alone: no relief nor imagery under them (at their ground's height, they would show through); the
  // camera settles on the meshes
  basemap: 'none',
  // 3D Tiles at once: the engine that draws them from the start, not after the one without them
  tiles3d: true,
});

// Two heavy meshes drawn at once: the 2022 one coarser than the Lille example's. The 2018 one is ContextCapture's (its
// tiles in the CESIUM_RTC extension): its geometric errors call for a lower threshold, for the same detail on screen
const before = map.addTiles3d({ url: `${PHOTOMESHES}/EMS_PM2018_Upgraded/tileset.json`, maxScreenSpaceError: 4 });
const after = map.addTiles3d({ url: `${PHOTOMESHES}/EMS_PM2022/tileset.json`, maxScreenSpaceError: 16 });

const line = element('line');
const place = (x: number) => {
  const width = map.getContainer().clientWidth;
  const position = Math.max(0, Math.min(width, x));

  line.style.left = `${position}px`;
  map.setSwipe({ position, layers: [before], other: [after] });
};

line.addEventListener('pointerdown', (e) => {
  line.setPointerCapture(e.pointerId);

  const move = (m: PointerEvent) => place(m.clientX - map.getContainer().getBoundingClientRect().left);
  const up = () => {
    line.removeEventListener('pointermove', move);
    line.removeEventListener('pointerup', up);
  };

  line.addEventListener('pointermove', move);
  line.addEventListener('pointerup', up);
  e.preventDefault();
});
place(map.getContainer().clientWidth / 2);
map.on('resize', ({ width }) => place(Math.min(width, Number.parseFloat(line.style.left) || width / 2)));
