import { describe, expect, test } from 'bun:test';
import { coniferModel, treeModel } from '../../src/basemap/models/trees.ts';
import type { StyleLayer } from '../../src/basemap/vectorstyle.ts';
import { coniferShare, isWoodland, treeSpacing } from '../../src/basemap/woods.ts';

describe('treeModel', () => {
  test('a glTF binary: its header, a JSON chunk of one mesh of two primitives in their colors, the binary after', () => {
    const glb = treeModel({ crown: [0, 1, 0, 1] });
    const view = new DataView(glb.buffer);

    expect(view.getUint32(0, true)).toBe(0x46546c67);
    expect(view.getUint32(8, true)).toBe(glb.length);

    const jsonLength = view.getUint32(12, true);
    const json = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + jsonLength)));
    const binLength = view.getUint32(20 + jsonLength, true);

    expect(json.meshes[0].primitives).toHaveLength(2);
    expect(json.materials[1].pbrMetallicRoughness.baseColorFactor).toEqual([0, 1, 0, 1]);
    // Every view within the binary chunk, which ends the file
    expect(
      json.bufferViews.every(
        (v: { byteOffset: number; byteLength: number }) => v.byteOffset + v.byteLength <= binLength,
      ),
    ).toBe(true);
    expect(28 + jsonLength + binLength).toBe(glb.length);
    // About 10 metres high, standing on its origin
    const crown = json.accessors[2];

    expect(crown.max[1]).toBeCloseTo(10.2);
    expect(json.accessors[0].min[1]).toBe(0);
  });

  test('a conifer: a trunk and its cones in their colors, some 11 metres high, narrow at the top', () => {
    const glb = coniferModel({ conifer: [0, 0, 1, 1] });
    const view = new DataView(glb.buffer);
    const jsonLength = view.getUint32(12, true);
    const json = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + jsonLength)));
    const crown = json.accessors[2];

    expect(json.meshes[0].primitives).toHaveLength(2);
    expect(json.materials[1].pbrMetallicRoughness.baseColorFactor).toEqual([0, 0, 1, 1]);
    expect(crown.max[1]).toBeCloseTo(11);
    expect(crown.max[0]).toBeCloseTo(2.4);
  });
});

describe('the trees far away', () => {
  test('simplified: a few times fewer triangles, as high', () => {
    const json = (glb: Uint8Array) => {
      const length = new DataView(glb.buffer).getUint32(12, true);

      return JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
    };
    const triangles = (glb: Uint8Array) =>
      json(glb)
        .accessors.filter((_: unknown, i: number) => i % 2 === 0)
        .reduce((n: number, a: { count: number }) => n + a.count / 3, 0);

    expect(triangles(treeModel({}, true)) * 3).toBeLessThan(triangles(treeModel()));
    expect(triangles(coniferModel({}, true)) * 3).toBeLessThan(triangles(coniferModel()));
    expect(json(treeModel({}, true)).accessors[2].max[1]).toBeCloseTo(10.2);
    expect(json(coniferModel({}, true)).accessors[2].max[1]).toBeCloseTo(11);
  });
});

describe('the conifers of a wood', () => {
  test("from OpenStreetMap's leaf type, PLAN IGN's nature, else OpenMapTiles' forests a third", () => {
    expect(coniferShare({ leaf_type: 'needleleaved' })).toBe(1);
    expect(coniferShare({ leaf_type: 'broadleaved', class: 'wood', subclass: 'forest' })).toBe(0);
    expect(coniferShare({ leaf_type: 'mixed' })).toBe(0.5);
    expect(coniferShare({ nature: 'Forêt fermée de conifères' })).toBe(1);
    expect(coniferShare({ nature: 'Forêt fermée de feuillus' })).toBe(0);
    expect(coniferShare({ nature: 'Forêt fermée mixte' })).toBe(0.5);
    expect(coniferShare({ class: 'wood', subclass: 'forest' })).toBeCloseTo(0.35);
    expect(coniferShare({ class: 'grass', subclass: 'park' })).toBe(0);
  });
});

describe('the layers trees grow on', () => {
  const fill = (id: string, sourceLayer: string): StyleLayer => ({ id, type: 'fill', 'source-layer': sourceLayer });

  test("woods, forests and grass, not the wooded relief of PLAN IGN, OpenMapTiles' protected areas nor other fills", () => {
    expect(isWoodland(fill('landcover_wood', 'landcover'))).toBe(true);
    expect(isWoodland(fill('landcover_grass', 'landcover'))).toBe(true);
    expect(isWoodland(fill('park', 'park'))).toBe(false);
    expect(isWoodland(fill('ocs - vegetation - forêt ouverte', 'ocs_vegetation_surf'))).toBe(true);
    expect(isWoodland(fill('orographie : relief - zone boisee', 'oro_relief'))).toBe(false);
    expect(isWoodland({ id: 'wood', type: 'line', 'source-layer': 'landcover' })).toBe(false);
    expect(treeSpacing(fill('landcover_grass', 'landcover'))).toBeGreaterThan(
      treeSpacing(fill('landcover_wood', 'landcover')),
    );
  });
});
