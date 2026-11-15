/** The controllers of an immersive session: the room's points as the map's, the rays on the ground, the gestures */
import { describe, expect, test } from 'bun:test';
import { anchor, groundHit, Hands, type Placed, toMap, type Vec3 } from '../../src/map/xr-hands.ts';

const PARIS: Placed = { center: [2.3499, 48.853], altitude: 35, scale: 1, heading: 0, lift: 0 };
/** Metres between two points close by (the sphere is enough at this scale) */
const apart = ([lon1, lat1]: readonly number[], [lon2, lat2]: readonly number[]) =>
  Math.hypot(((lon2 ?? 0) - (lon1 ?? 0)) * Math.cos(((lat1 ?? 0) * Math.PI) / 180), (lat2 ?? 0) - (lat1 ?? 0)) *
  111_195;

describe('immersive controllers', () => {
  test("the room's forward is the map's north, its right the east, at the heading and scale set", () => {
    const north = toMap(PARIS, [0, 0, -100]);
    const east = toMap(PARIS, [100, 0, 0]);

    expect(north[0]).toBeCloseTo(PARIS.center[0], 9);
    expect(north[1]).toBeGreaterThan(PARIS.center[1]);
    expect(apart(PARIS.center, north)).toBeCloseTo(100, 0);
    expect(east[0]).toBeGreaterThan(PARIS.center[0]);
    expect(apart(PARIS.center, east)).toBeCloseTo(100, 0);
    // A kilometre a metre: the table's metre ahead is a kilometre north
    expect(apart(PARIS.center, toMap({ ...PARIS, scale: 1000 }, [0, 0, -1]))).toBeCloseTo(1000, -1);
    // Turned a quarter: the room's forward is the map's east or west, the same distance away
    const turned = toMap({ ...PARIS, heading: 90 }, [0, 0, -100]);

    expect(turned[1]).toBeCloseTo(PARIS.center[1], 6);
    expect(apart(PARIS.center, turned)).toBeCloseTo(100, 0);
  });

  test('anchor puts a point of the map under a point of the room', () => {
    const point: Vec3 = [3, 1, -7];
    const target: [number, number] = [2.36, 48.86];

    for (const p of [PARIS, { ...PARIS, scale: 500, heading: 37 }]) {
      const at = toMap(anchor(p, point, target), point);

      expect(apart(at, target)).toBeLessThan(1e-3);
    }
  });

  test("a ray meets the map's ground at its lift, not pointing up nor past its reach", () => {
    expect(groundHit(PARIS, [0, 1.6, 0], [0, -1, -1], 100)).toEqual([0, 0, -1.6]);
    // On a table: the ground 0.8 m up
    expect(groundHit({ ...PARIS, lift: 0.8 }, [0, 1.6, 0], [0, -1, -1], 100)?.[2]).toBeCloseTo(-0.8, 9);
    expect(groundHit(PARIS, [0, 1.6, 0], [0, 0.2, -1], 100)).toBeUndefined();
    expect(groundHit(PARIS, [0, 1.6, 0], [0, -0.001, -1], 100)).toBeUndefined();
    // Under the ground already: behind the ray
    expect(groundHit({ ...PARIS, lift: 2 }, [0, 1.6, 0], [0, -1, 0], 100)).toBeUndefined();
  });

  test('a hand gripping drags the map: the point it took follows it, up and down too', () => {
    const hands = new Hands<string>();

    hands.grip(PARIS, 'right', [0, 1, 0]);

    const held = toMap(PARIS, [0, 1, 0]);
    const moved = hands.move(PARIS, new Map([['right', [1.5, 1.2, -2] as Vec3]]));

    expect(apart(toMap(moved, [1.5, 1.2, -2]), held)).toBeLessThan(1e-3);
    expect(moved.lift).toBeCloseTo(0.2, 9);
    expect(moved.scale).toBe(1);
    // Let go: the map stays where it was left
    hands.release(moved, 'right', new Map());
    expect(hands.gripping).toBe(false);
    expect(hands.move(moved, new Map([['right', [9, 9, 9] as Vec3]]))).toBe(moved);
  });

  test('two hands scale the map by their distance and turn it by their direction, each keeping what it took', () => {
    const table: Placed = { ...PARIS, scale: 1000, lift: 0.8 };
    const hands = new Hands<string>();
    const [left, right]: [Vec3, Vec3] = [
      [-0.2, 1, -0.5],
      [0.2, 1, -0.5],
    ];

    hands.grip(table, 'left', left);
    hands.grip(table, 'right', right);

    const held = [toMap(table, left), toMap(table, right)] as const;
    // Twice as far apart, and turned a quarter (the right hand now ahead of the left)
    const [left2, right2]: [Vec3, Vec3] = [
      [0, 1, -0.1],
      [0, 1, -0.9],
    ];
    const moved = hands.move(
      table,
      new Map([
        ['left', left2],
        ['right', right2],
      ]),
    );

    expect(moved.scale).toBeCloseTo(500, 6);
    // Within a few centimetres of the map (a hundredth of a millimetre of the room at 1:500): degrees a metre taken at
    // the center's latitude, the hands some 400 m of the map from it
    expect(apart(toMap(moved, left2), held[0])).toBeLessThan(0.05);
    expect(apart(toMap(moved, right2), held[1])).toBeLessThan(0.05);
    // One lets go: the other drags on from where it is
    hands.release(moved, 'left', new Map([['right', right2]]));

    const dragged = hands.move(moved, new Map([['right', [0.3, 1, -0.9] as Vec3]]));

    expect(dragged.scale).toBeCloseTo(500, 6);
    expect(apart(toMap(dragged, [0.3, 1, -0.9]), held[1])).toBeLessThan(0.05);
  });
});
