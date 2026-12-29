/** What iTowns' point cloud draws and still loads, from the nodes it chose for the view */
import { expect, test } from 'bun:test';
import { pointsComplete, pointsDrawn } from './point-nodes.ts';

test('a node still loading is not drawn, and the cloud is not complete', () => {
  const loaded = { numPoints: 1000, obj: {} };

  expect(pointsDrawn([loaded, { numPoints: 500 }])).toBe(1000);
  expect(pointsComplete([loaded, { numPoints: 500 }])).toBe(false);
  // Its page of the hierarchy not read yet: its count is not known
  expect(pointsDrawn([loaded, { numPoints: -1 }])).toBe(1000);
  expect(pointsComplete([loaded, { numPoints: -1 }])).toBe(false);
});

test('complete once every node chosen is loaded, those without points left out', () => {
  expect(pointsComplete([{ numPoints: 1000, obj: {} }, { numPoints: 0 }])).toBe(true);
});
