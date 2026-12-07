import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { colladaImages, parseCollada } from '../../src/city/collada.ts';

/** The JSON chunk of a glTF binary, and the floats of an accessor */
const read = (glb: Uint8Array) => {
  const view = new DataView(glb.buffer);
  const length = view.getUint32(12, true);
  const gltf = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
  const bin = 28 + length;
  const floats = (accessor: number): number[] => {
    const a = gltf.accessors[accessor];
    const v = gltf.bufferViews[a.bufferView];
    const size = a.type === 'VEC3' ? 3 : 2;

    return [...new Float32Array(glb.buffer.slice(bin + v.byteOffset, bin + v.byteOffset + a.count * size * 4))].map(
      (x) => Math.round(x * 1000) / 1000 + 0,
    );
  };

  return { gltf, floats };
};

/** A quad 200 × 100 centimetres lying on z = 0, a polylist, its node moved 1 m up (Z_UP), in a red material */
const QUAD = `<?xml version="1.0"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
  <asset><unit name="centimeter" meter="0.01"/><up_axis>Z_UP</up_axis></asset>
  <library_images><image id="brick"><init_from>textures/brick.jpg</init_from></image></library_images>
  <library_effects>
    <effect id="red-fx"><profile_COMMON><technique sid="t"><lambert>
      <diffuse><color>1 0 0 1</color></diffuse><transparency><float>0.5</float></transparency>
    </lambert></technique></profile_COMMON></effect>
  </library_effects>
  <library_materials><material id="red"><instance_effect url="#red-fx"/></material></library_materials>
  <library_geometries>
    <geometry id="quad"><mesh>
      <source id="p"><float_array id="pa" count="12">0 0 0 200 0 0 200 100 0 0 100 0</float_array>
        <technique_common><accessor source="#pa" count="4" stride="3"/></technique_common></source>
      <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
      <polylist material="side" count="1"><input semantic="VERTEX" source="#v" offset="0"/>
        <vcount>4</vcount><p>0 1 2 3</p></polylist>
    </mesh></geometry>
  </library_geometries>
  <library_visual_scenes><visual_scene id="s">
    <node><translate>0 0 100</translate>
      <instance_geometry url="#quad"><bind_material><technique_common>
        <instance_material symbol="side" target="#red"/>
      </technique_common></bind_material></instance_geometry>
    </node>
  </visual_scene></library_visual_scenes>
  <scene><instance_visual_scene url="#s"/></scene>
</COLLADA>`;

describe('COLLADA', () => {
  test('its meshes in metres, turned from Z up to glTF Y up, where its nodes put them; its materials bound', () => {
    const { gltf, floats } = read(parseCollada(QUAD));
    const [primitive] = gltf.meshes[0].primitives;

    // x stays, z up becomes y, y becomes -z; the node 1 m up
    expect(floats(primitive.attributes.POSITION)).toEqual([0, 1, 0, 2, 1, 0, 2, 1, -1, 0, 1, -1]);
    // The quad fanned into two triangles
    expect(gltf.accessors[primitive.indices].count).toBe(6);
    expect(gltf.materials[primitive.material].pbrMetallicRoughness.baseColorFactor).toEqual([1, 0, 0, 0.5]);
    expect(gltf.materials[primitive.material].alphaMode).toBe('BLEND');
  });

  test('the textures it needs; not a COLLADA document', () => {
    expect(colladaImages(QUAD)).toEqual(['textures/brick.jpg']);
    expect(() => parseCollada('<kml/>')).toThrow('not a COLLADA document');
  });

  test('the characterization fixture is what it reads (collada.json, read by the Rust reader too)', () => {
    const data = join(import.meta.dir, '../../../../crates/technique/graphic-engine/data');
    const fixture = JSON.parse(readFileSync(join(data, 'collada.json'), 'utf8'));

    Object.entries(fixture.documents).forEach(([name, expected]) => {
      const { imagePaths, primitives } = expected as { imagePaths: string[]; primitives: Record<string, unknown>[] };
      const source = readFileSync(join(data, 'collada', name), 'utf8');
      const images = { 'textures/brick.png': new Uint8Array(readFileSync(join(data, 'collada/textures/brick.png'))) };
      const { gltf } = read(parseCollada(source, images));
      type Primitive = { attributes: { POSITION: number }; indices: number; material: number };

      expect(colladaImages(source)).toEqual(imagePaths);
      expect(
        (gltf.meshes[0].primitives as Primitive[]).map((p) => ({
          vertices: gltf.accessors[p.attributes.POSITION].count,
          triangles: gltf.accessors[p.indices].count / 3,
          color: gltf.materials[p.material].pbrMetallicRoughness.baseColorFactor,
        })),
      ).toEqual(primitives.map(({ vertices, triangles, color }) => ({ vertices, triangles, color })));
    });
  });
});
