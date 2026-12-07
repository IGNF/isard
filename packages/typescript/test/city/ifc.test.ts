import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { type IfcPlace, type IfcPlacing, placeIfc, storeyModel } from '../../src/city/ifc.ts';
import { getCrs } from '../../src/geodesy/crs.ts';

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

describe('IFC placing', () => {
  test("by its map conversion: the origin taken to the CRS's eastings and northings, its north turned by its x axis", () => {
    // buildingSMART's architecture: millimetres, its x axis at 60° from the grid's east, UTM zone 60 south
    const map = [729013.3488297004, 9063992.684697364, 1.3, 0.5, 0.8660254037844387, 0.001];
    const place = placeIfc({ shift: [0, 0, 0], unit: 0.001, map, crs: 'EPSG:32760' });
    const [lon, lat] = getCrs('EPSG:32760').inverse([729013.3488297004, 9063992.684697364]);

    expect(place?.from).toBe('map');
    expect(place?.lonLat[0]).toBeCloseTo(lon ?? 0, 9);
    expect(place?.lonLat[1]).toBeCloseTo(lat ?? 0, 9);
    expect(place?.elevation).toBeCloseTo(1.3);
    // Its y 60° counterclockwise from the grid's north, the grid's north 0.3° east of the true north there
    expect(place?.heading).toBeCloseTo(-60.3, 1);

    // web-ifc's shift undone: the origin 10 m along the file's x (east-north-east) of the conversion's point
    const shifted = placeIfc({ shift: [-10, 0, 0], unit: 0.001, map, crs: 'EPSG:32760' });
    const [x, y] = getCrs('EPSG:32760').forward(shifted?.lonLat ?? [0, 0]);

    expect((x ?? 0) - 729013.3488297004).toBeCloseTo(5, 3);
    expect((y ?? 0) - 9063992.684697364).toBeCloseTo(8.66, 2);
  });

  test("else by its site's latitude and longitude, turned by its true north; none without", () => {
    // FZK-Haus: its true north 50° from its y
    const place = placeIfc({ shift: [0, 0, 0], unit: 1, site: [8.4365, 49.1004, 110], north: [0.766, 0.6428] });

    expect(place).toMatchObject({ lonLat: [8.4365, 49.1004], elevation: 110, from: 'site' });
    expect(place?.heading).toBeCloseTo(-50, 1);
    expect(placeIfc({ shift: [0, 0, 0], unit: 1 })).toBeUndefined();
    // A CRS isard does not know: the site's position
    expect(
      placeIfc({ shift: [0, 0, 0], unit: 1, map: [0, 0, 0, 1, 0, 1], crs: 'EPSG:9999', site: [2, 48, 0] })?.from,
    ).toBe('site');
  });
});

describe('IFC characterization (tests/fixtures/ifc-place.json, ifc-model.json)', () => {
  const placeFixture = JSON.parse(
    readFileSync(join(import.meta.dir, '../../../../tests/fixtures/ifc-place.json'), 'utf8'),
  );
  const modelFixture = JSON.parse(
    readFileSync(join(import.meta.dir, '../../../../tests/fixtures/ifc-model.json'), 'utf8'),
  );

  test('placeIfc places each recorded case as recorded', () => {
    const { degrees, metres, heading } = placeFixture.tolerance;

    placeFixture.cases.forEach(({ placing, place }: { placing: IfcPlacing; place: IfcPlace | null }) => {
      const placed = placeIfc(placing);

      if (!place) {
        expect(placed).toBeUndefined();

        return;
      }
      expect(placed?.from).toBe(place.from);
      expect(Math.abs((placed?.lonLat[0] ?? 0) - place.lonLat[0])).toBeLessThan(degrees);
      expect(Math.abs((placed?.lonLat[1] ?? 0) - place.lonLat[1])).toBeLessThan(degrees);
      expect(Math.abs((placed?.elevation ?? 0) - place.elevation)).toBeLessThan(metres);
      expect(Math.abs((placed?.heading ?? 0) - place.heading)).toBeLessThan(heading);
    });
  });

  test('storeyModel makes the recorded primitives of the recorded parts', () => {
    const { parts, primitives } = modelFixture.storey;
    const { gltf, values } = read(
      storeyModel(
        parts.map(
          (p: {
            feature: number;
            color: [number, number, number, number];
            positions: number[];
            indices: number[];
          }) => ({
            ...p,
            positions: Float32Array.from(p.positions),
            indices: Uint32Array.from(p.indices),
          }),
        ),
      ),
    );

    expect(
      gltf.meshes[0].primitives.map((p: { attributes: { POSITION: number; _BATCHID: number }; indices: number }) => ({
        positions: values(p.attributes.POSITION),
        features: values(p.attributes._BATCHID),
        indices: values(p.indices),
      })),
    ).toEqual(
      primitives.map(({ positions, features, indices }: Record<string, number[]>) => ({
        positions,
        features,
        indices,
      })),
    );
  });
});
