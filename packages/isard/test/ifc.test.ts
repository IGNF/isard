import { describe, expect, test } from 'bun:test';
import { storeyModel } from '../src/data/ifc.ts';

/** The JSON chunk of a glTF binary, and the values of an accessor */
const read = (glb: Uint8Array) => {
  const length = new DataView(glb.buffer).getUint32(12, true);
  const gltf = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
  const bin = 28 + length;
  const values = (accessor: number): number[] => {
    const a = gltf.accessors[accessor];
    const v = gltf.bufferViews[a.bufferView];
    const size = { SCALAR: 1, VEC2: 2, VEC3: 3 }[a.type as 'SCALAR'] ?? 1;
    const bytes = glb.buffer.slice(bin + v.byteOffset, bin + v.byteOffset + a.count * size * 4);

    return [...(a.componentType === 5125 ? new Uint32Array(bytes) : new Float32Array(bytes))];
  };

  return { gltf, values };
};

/** A triangle of an element (`feature`), in a color, at height `y` */
const part = (feature: number, color: [number, number, number, number], y: number) => ({
  feature,
  color,
  positions: Float32Array.of(0, y, 0, 1, y, 0, 0, y, 1),
  indices: Uint32Array.of(0, 1, 2),
});

describe('IFC storeys', () => {
  test("a primitive per color, each vertex its element's feature (_BATCHID), the indices offset", () => {
    const glass: [number, number, number, number] = [0.6, 0.8, 0.9, 0.4];
    const wall: [number, number, number, number] = [0.8, 0.8, 0.8, 1];
    const { gltf, values } = read(storeyModel([part(0, wall, 0), part(3, glass, 1), part(5, wall, 2)]));
    const [walls, windows] = gltf.meshes[0].primitives;

    expect(gltf.meshes[0].primitives.length).toBe(2);
    expect(values(walls.attributes._BATCHID)).toEqual([0, 0, 0, 5, 5, 5]);
    expect(values(windows.attributes._BATCHID)).toEqual([3, 3, 3]);
    // The second wall's triangle after the first's vertices
    expect(values(walls.indices)).toEqual([0, 1, 2, 3, 4, 5]);
    expect(gltf.materials[windows.material].alphaMode).toBe('BLEND');
    expect(gltf.materials[walls.material].pbrMetallicRoughness.baseColorFactor[3]).toBeCloseTo(1);
  });
});
