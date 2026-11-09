/** The example three.js in the map: its scene, in metres around an anchor (x east, y north, z up), and its moves */
import type { FeatureHit, LonLat } from 'isard';
import type { ThreeLayer } from 'isard/three';
import {
  BoxGeometry,
  DirectionalLight,
  Group,
  HemisphereLight,
  type Intersection,
  Mesh,
  MeshLambertMaterial,
  Scene,
  SphereGeometry,
  TorusKnotGeometry,
} from 'three';

export const ANCHOR: LonLat = [2.4225, 48.8452];
export const BOX: [number, number, number, number] = [2.414, 48.84, 2.432, 48.851];
export const CAMERA = { center: ANCHOR, zoom: 16.6, pitch: 60, bearing: -25 };
// `?still`: the scene drawn at a fixed time, without animation (the visual tests)
export const still = new URLSearchParams(location.search).has('still');

/** The scene, and how it moves at a time in seconds */
export const makeScene = () => {
  const scene = new Scene();

  scene.add(new HemisphereLight(0xffffff, 0x8899aa, 1.6));

  const sun = new DirectionalLight(0xffffff, 2.2);

  sun.position.set(0.5, -0.8, 1);
  scene.add(sun);

  // A knot hovering over the roofs
  const knot = new Mesh(new TorusKnotGeometry(14, 4, 160, 20), new MeshLambertMaterial({ color: 0xe8553b }));

  knot.name = 'the knot';
  knot.position.set(0, 0, 60);
  scene.add(knot);

  // Cubes circling at street level: they pass behind the buildings
  const ring = new Group();
  const colors = [0x2f7de1, 0x2bb673, 0xf2b134, 0x8e5bd6, 0x1fb5c4, 0xe0457b];

  colors.forEach((color, i) => {
    const cube = new Mesh(new BoxGeometry(14, 14, 14), new MeshLambertMaterial({ color }));
    const angle = (i / colors.length) * Math.PI * 2;

    cube.name = `cube ${i + 1}`;
    cube.position.set(Math.cos(angle) * 140, Math.sin(angle) * 140, 12);
    ring.add(cube);
  });
  scene.add(ring);

  // A balloon bobbing between the buildings, 200 m to the north-east
  const balloon = new Mesh(new SphereGeometry(10, 32, 16), new MeshLambertMaterial({ color: 0xffd23f }));

  balloon.name = 'the balloon';
  balloon.position.set(140, 160, 25);
  scene.add(balloon);

  const animate = (t: number) => {
    knot.rotation.set(t * 0.6, 0, t * 0.9);
    ring.rotation.z = t * 0.25;
    ring.children.forEach((cube) => {
      cube.rotation.set(t, t * 0.7, 0);
    });
    balloon.position.z = 25 + Math.sin(t * 1.5) * 6;
  };

  animate(2);

  return { scene, animate };
};

/** What a click picked, named: an object of the scene (three's `Intersection`), a building standing before it, nothing */
export const pickedName = (hit: FeatureHit | undefined, three: ThreeLayer): string => {
  if (hit?.layer === three.layer) {
    const object = hit.object as Intersection | undefined;

    return object?.object.name ?? 'the scene';
  }

  return hit ? 'a building' : 'nothing';
};
