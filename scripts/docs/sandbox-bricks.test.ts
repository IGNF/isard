/** The sandbox's bricks, those read from the examples (scripts/docs/bricks.ts) and the page's (docs/.vitepress/theme/sandbox/
 * bricks.ts): each compiles on its own against isard's types on a map, its imports added; each description is valid by
 * the map's schema; adding them keeps a file's code and a description */
import { describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import Ajv from 'ajv';
import ts from 'typescript';
import { type BrickSpec, CURATED, withImports, withSpec } from '../../docs/.vitepress/theme/sandbox/bricks.ts';
import { mapSchema } from '../build/api/schema.ts';
import { bricksOf, readBricks, specOf } from './bricks.ts';

const root = join(import.meta.dir, '../..');
const BRICKS = [...CURATED, ...readBricks()];

/** A brick's place in a map's description, as a whole description */
const descriptionOf = (spec: BrickSpec): Record<string, unknown> => {
  if ('layer' in spec) return { layers: [spec.layer] };
  if ('control' in spec) return { controls: [spec.control] };

  return spec.scene;
};
const source = join(root, 'packages/typescript/src');

/** Each brick in a file of its own, on a map, its imports added as the sandbox adds them */
const files = new Map(
  BRICKS.map((brick, i) => [
    join(root, `bricks/brick-${i}.ts`),
    `${withImports("import type { GeoMap } from 'isard';", brick.imports)}\n\ndeclare const map: GeoMap;\n\n${brick.code}\n\nexport {};\n`,
  ]),
);

describe('the sandbox bricks', () => {
  test('each compiles against isard on a map, what it imports added', () => {
    const { config } = ts.readConfigFile(join(root, 'packages/typescript/tsconfig.json'), ts.sys.readFile);
    // Its own options, but not its root: the bricks are not under it
    const { rootDir: _, ...options } = ts.parseJsonConfigFileContent(
      config,
      ts.sys,
      join(root, 'packages/typescript'),
    ).options;
    const host = ts.createCompilerHost(options);
    const read = host.getSourceFile.bind(host);

    host.getSourceFile = (name, version) => {
      const text = files.get(name);

      return text === undefined ? read(name, version) : ts.createSourceFile(name, text, version);
    };
    host.fileExists = (name) => files.has(name) || ts.sys.fileExists(name);

    const program = ts.createProgram(
      [...files.keys()],
      {
        ...options,
        noEmit: true,
        baseUrl: root,
        paths: {
          isard: [join(source, 'index.ts')],
          'isard/ui': [join(root, 'packages/ui/src/index.ts')],
          'isard/react': [join(source, 'react/index.ts')],
          'isard/*': [join(source, '*.ts')],
        },
        noUnusedLocals: false,
      },
      host,
    );
    const errors = [...files.keys()].flatMap((name) => {
      const file = program.getSourceFile(name);

      return [...program.getSemanticDiagnostics(file), ...program.getSyntacticDiagnostics(file)].map(
        (d) =>
          `${BRICKS[[...files.keys()].indexOf(name)]?.title}: ${ts.flattenDiagnosticMessageText(d.messageText, '\n')}`,
      );
    });

    expect(errors).toEqual([]);
  }, 120_000);

  test("each description is valid by the map's schema", () => {
    const validate = new Ajv({ allErrors: true, strict: false }).compile(mapSchema());
    const invalid = BRICKS.flatMap(({ title, spec }) => {
      if (!spec) return [];

      const description = descriptionOf(spec);

      return validate(description) ? [] : [`${title}: ${JSON.stringify(validate.errors?.slice(0, 2))}`];
    });

    expect(invalid).toEqual([]);
  });

  test("imports join a file's existing ones or come after its last; a name there is not added twice", () => {
    const file = "import { GeoMap } from 'isard';\nimport { element } from '../shared/page.ts';\n\nconst map = 1;\n";

    expect(withImports(file, ['ScaleControl'])).toContain("import { GeoMap, ScaleControl } from 'isard';");
    expect(withImports(file, ['GeoMap'])).toBe(file);
    expect(withImports(file, [['isard/geoplateforme', 'batiments3d']]).split('\n')[2]).toBe(
      "import { batiments3d } from 'isard/geoplateforme';",
    );
  });

  test('a description gets a layer, a control, settings of the scene; what is not one is left as it is', () => {
    const text = '{ "zoom": 10, "layers": [{ "type": "raster", "url": "x" }] }';
    const added = JSON.parse(
      withSpec(withSpec(withSpec(text, { layer: { type: 'lines', data: 'y' } }), { control: { type: 'scale' } }), {
        scene: { zoom: 12 },
      }),
    );

    expect(added).toEqual({
      zoom: 12,
      layers: [
        { type: 'raster', url: 'x' },
        { type: 'lines', data: 'y' },
      ],
      controls: [{ type: 'scale' }],
    });
    expect(withSpec('not json', { scene: { zoom: 1 } })).toBe('not json');
  });

  test("a region of an example is a brick: its code dedented, what it uses of isard's imports, its group and title", () => {
    const [brick, ...more] = bricksOf(
      'demo',
      [
        "import { GeoMap, ScaleControl, geoplateformeWmts } from 'isard';",
        "import { batiments3d } from 'isard/geoplateforme';",
        "import { element } from '../shared/page.ts';",
        '',
        "const map = await GeoMap.create(element('map'));",
        'if (map) {',
        '  // #region brick: Layers / Buildings',
        '  const buildings = map.addTiles3d(batiments3d());',
        '  // #endregion',
        '}',
      ].join('\n'),
    );

    expect(more).toEqual([]);
    expect(brick).toEqual({
      group: 'Layers',
      title: 'Buildings',
      code: 'const buildings = map.addTiles3d(batiments3d());',
      example: 'demo',
      imports: [['isard/geoplateforme', 'batiments3d']],
    });
    expect(() => bricksOf('demo', '// #region brick: A / B\nmap.addMgrsGrid();')).toThrow('not closed');
  });

  test('a call of literals has its place in a description, by its method; anything else none', () => {
    expect(specOf("map.addTiles3d({ url: 'x', maxScreenSpaceError: 16 });")).toEqual({
      layer: { type: 'tiles3d', url: 'x', maxScreenSpaceError: 16 },
    });
    expect(specOf("const lines = map.addLines({ data: 'y', width: [[9, 0.5], [14, 2]] });")).toEqual({
      layer: {
        type: 'lines',
        data: 'y',
        width: [
          [9, 0.5],
          [14, 2],
        ],
      },
    });
    expect(specOf("await map.load({ type: 'pmtiles', url: 'z' });")).toEqual({ layer: { type: 'pmtiles', url: 'z' } });
    expect(specOf("map.addControl(new NavigationControl({ visualizePitch: true }), 'top-left');")).toEqual({
      control: { type: 'navigation', position: 'top-left', visualizePitch: true },
    });
    expect(specOf("map.setBasemap('ign-ortho');")).toEqual({ scene: { basemap: 'ign-ortho' } });
    expect(specOf('map.flyTo({ center: [6.86, 45.83], zoom: 13 });')).toEqual({
      scene: { center: [6.86, 45.83], zoom: 13 },
    });
    // A function, a name, two statements: no place in a description
    expect(specOf("map.addLines({ data, color: '#fff' });")).toBeUndefined();
    expect(specOf("map.addFills({ data: 'x', color: (p) => p.color });")).toBeUndefined();
    expect(specOf("map.setBasemap('ign-ortho');\nmap.setTerrain('ign');")).toBeUndefined();
    expect(specOf('map.addMgrsGrid();')).toBeUndefined();
  });

  test('the examples give their bricks, each with its example', () => {
    const read = readBricks();

    expect(read.length).toBeGreaterThanOrEqual(12);
    expect(read.every((b) => b.example && b.code.length > 0)).toBe(true);
    expect(new Set(read.map((b) => `${b.group}/${b.title}`)).size).toBe(read.length);
  });
});
