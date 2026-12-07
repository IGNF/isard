import { describe, expect, test } from 'bun:test';
import type { ModelLayer, ModelOptions } from '../../src/city/models.api.ts';
import { addTrees, treeKind } from '../../src/city/trees.ts';
import type { Feature } from '../../src/data/features.ts';
import type { ModelInstance } from '../../src/types.api.ts';

describe('trees at points', () => {
  test("a tree's kind from its leaf type, else its genus", () => {
    expect(treeKind({ leaf_type: 'needleleaved' })).toBe('conifer');
    expect(treeKind({ leaf_type: 'broadleaved', genre: 'Pinus' })).toBe('broadleaved');
    expect(treeKind({ genre: 'Pinus', espece: 'nigra' })).toBe('conifer');
    expect(treeKind({ genus: 'Cedrus' })).toBe('conifer');
    expect(treeKind({ species: 'Platanus x hispanica' })).toBe('broadleaved');
    expect(treeKind({})).toBe('broadleaved');
  });

  test('each kind on its layer, the conifers going with the broadleaved; scaled to their height', () => {
    const made: ModelOptions[] = [];
    const addModels = (options: ModelOptions) => {
      made.push(options);

      return { companions: [] as unknown[] } as unknown as ModelLayer;
    };
    const point = (lon: number, properties: Record<string, unknown>): Feature => ({
      type: 'Feature',
      properties,
      geometry: { type: 'Point', coordinates: [lon, 48] },
    });
    // The trees are given as instances, not packed numbers
    const standing = (options: ModelOptions | undefined): readonly ModelInstance[] =>
      Array.isArray(options?.instances) ? options.instances : [];
    const layer = addTrees(addModels, {
      data: [point(2, { genre: 'Platanus', hauteurenm: 20.4 }), point(3, { genre: 'Pinus' }), point(4, {})],
    });

    expect(made).toHaveLength(2);
    expect(layer.companions).toHaveLength(1);
    // A plane tree twice the model's height, another broadleaved of the default height; a pine of 10 m
    expect(standing(made[0]).map((i) => [i.lonLat?.[0], i.scale])).toEqual([
      [2, 2],
      [4, 10 / 10.2],
    ]);
    expect(standing(made[1]).map((i) => [i.lonLat?.[0], i.scale])).toEqual([[3, 10 / 11]]);
  });
});
