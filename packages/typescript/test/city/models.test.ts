import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { givenWith, modelFile, modelNumbers } from '../../src/city/model-numbers.ts';

const PATH = join(import.meta.dir, '../../../../tests/fixtures/model-instances.json');

/** The numbers handed to the engine, a number that is not one as null */
interface EngineNumbers {
  instances: (number | null)[];
  indices: number[];
  times: (number | null)[];
  points: (number | null)[];
  lengths: number[];
}

interface Case {
  name: string;
  instances: Parameters<typeof modelNumbers>[0];
  engine: EngineNumbers;
}

/** JSON has no NaN: a number that is not one written as null */
const plain = (numbers: ArrayLike<number>): (number | null)[] =>
  Array.from(numbers, (n) => (Number.isNaN(n) ? null : n));

const engineOf = (instances: Case['instances']): EngineNumbers => {
  const { instances: numbers, indices, times, points, lengths } = modelNumbers(instances);

  return {
    instances: plain(numbers),
    indices: Array.from(indices),
    times: plain(times),
    points: plain(points),
    lengths: Array.from(lengths),
  };
};

describe('models', () => {
  test("the instances' numbers handed to the engine are the shared fixture's (tests/fixtures/model-instances.json)", () => {
    const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as { cases: Case[] };

    // A JSON null in a position stands for a value that is not a number
    const cases = fixture.cases.map((c) => ({
      ...c,
      instances: c.instances.map((i) =>
        i.lonLat ? { ...i, lonLat: i.lonLat.map((v) => v ?? Number.NaN) as [number, number] } : i,
      ),
    }));

    if (process.env.ISARD_RECORD_MODELS) {
      fixture.cases.forEach((c, k) => {
        c.engine = engineOf(cases[k]?.instances ?? []);
      });
      writeFileSync(PATH, `${JSON.stringify(fixture, null, 2)}\n`);
    }

    cases.forEach((c) => {
      expect({ [c.name]: engineOf(c.instances) }).toEqual({ [c.name]: c.engine });
    });
  });

  test("a COLLADA document's bytes given with its textures: a URL for each by its path, until the layer is removed", () => {
    const file = modelFile({
      data: new Uint8Array([1]),
      format: 'collada',
      images: { 'textures/brick.png': new Uint8Array([2]) },
      instances: [],
    });
    const given = givenWith(file.url)?.images;

    expect(file.url).toStartWith('blob:');
    expect(Object.keys(given ?? {})).toEqual(['textures/brick.png']);
    expect(given?.['textures/brick.png']).toStartWith('blob:');
    file.release();
    expect(givenWith(file.url)).toBeUndefined();
  });
});

describe("a model's path and what is given with its file", () => {
  test('a path of three points and two times: two points sent, the next path read at its own', () => {
    const numbers = modelNumbers([
      {
        lonLat: [2, 48],
        path: {
          times: [0, 10],
          points: [
            [2, 48, 0],
            [2.1, 48, 0],
            [2.2, 48, 0],
          ],
        },
      },
      { lonLat: [3, 48], path: { times: [5], points: [[3, 48, 0]] } },
    ] as never);

    expect(Array.from(numbers.lengths)).toEqual([2, 1]);
    expect(Array.from(numbers.times)).toEqual([0, 10, 5]);
    expect(numbers.points).toHaveLength(3 * numbers.times.length);
  });

  test('two layers of one IFC file: the first removed, the other keeps its own web-ifc', () => {
    const webIfc = { api: async () => undefined } as never;
    const make = () => modelFile({ url: 'https://t/house.ifc', webIfc } as never);
    const [first, second] = [make(), make()];

    first.release();
    expect(givenWith('https://t/house.ifc')?.webIfc).toBe(webIfc);
    second.release();
    expect(givenWith('https://t/house.ifc')).toBeUndefined();
  });
});
