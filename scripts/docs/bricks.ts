/**
 * The sandbox's bricks, read from the examples: each `// #region brick: <group> / <title>` … `// #endregion` of an
 * example's TypeScript version (`examples/<slug>/main.ts`) is one, its code what the region holds (dedented), what it
 * imports from isard the names of the example's imports from `isard` or `isard/…` it uses, its place in a map's
 * description found when it is one call of literals (`map.add({…})`, `map.load({…})`, `map.addLines({…})` and the
 * other `add…` of a layer type, `map.addControl(new …Control({…}), '…')`, `map.setBasemap('…')`, `setTerrain`,
 * `setProjection`, `flyTo`, `easeTo`, `setCamera`). A region uses
 * only `map`, what it defines and what it imports: scripts/docs/sandbox-bricks.test.ts compiles each on its own. Written by
 * scripts/docs/sandbox.ts into the site (`sandbox/bricks.json`).
 */
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import ts from 'typescript';
import type { Brick, BrickSpec } from '../../docs/.vitepress/theme/sandbox/bricks.ts';

const examples = join(import.meta.dir, '../../examples');

/** The opening of a region, its group and title */
const OPEN = /^\s*\/\/ #region brick:\s*(.+?)\s*\/\s*(.+?)\s*$/;
const CLOSE = /^\s*\/\/ #endregion\b/;

/** The controls a description names by type, by their class */
const CONTROLS: Record<string, string> = {
  NavigationControl: 'navigation',
  ScaleControl: 'scale',
  SearchControl: 'search',
  CoordinatesControl: 'coordinates',
  MinimapControl: 'minimap',
  TimeControl: 'time',
  AttributionControl: 'attribution',
};

/** The layer types of a description, by the method that adds each (`map.addLines` a `'lines'`) */
const LAYERS: Record<string, string> = {
  addLines: 'lines',
  addCircles: 'circles',
  addFills: 'fills',
  addVolumes: 'volumes',
  addSymbols: 'symbols',
  addExtrusions: 'extrusions',
  addRaster: 'raster',
  addGround: 'ground',
  addShaderLayer: 'shader',
  addNetwork: 'network',
  addTiles3d: 'tiles3d',
  addPointCloud: 'pointcloud',
  addModels: 'models',
  addTrees: 'trees',
  addFlow: 'flow',
  addSplats: 'splats',
  addPmtiles: 'pmtiles',
  addMbtiles: 'mbtiles',
  addGeoPackage: 'geopackage',
  addNitf: 'nitf',
  addPhoto: 'photo',
};

/** The settings of the scene a call of one literal sets, by method */
const SCENE: Record<string, string> = { setBasemap: 'basemap', setTerrain: 'terrain', setProjection: 'projection' };
/** The camera's moves, their literal the description's camera */
const CAMERA = new Set(['flyTo', 'easeTo', 'setCamera']);

/** A literal's value (strings, numbers, booleans, null, arrays and objects of them); undefined for anything else */
const literal = (node: ts.Expression): unknown => {
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  if (ts.isNumericLiteral(node)) return Number(node.text);
  if (ts.isPrefixUnaryExpression(node) && node.operator === ts.SyntaxKind.MinusToken) {
    const value = literal(node.operand);

    return typeof value === 'number' ? -value : undefined;
  }
  if (node.kind === ts.SyntaxKind.TrueKeyword) return true;
  if (node.kind === ts.SyntaxKind.FalseKeyword) return false;
  if (node.kind === ts.SyntaxKind.NullKeyword) return null;
  if (ts.isArrayLiteralExpression(node)) {
    const values = node.elements.map((e) => literal(e));

    return values.some((v) => v === undefined) ? undefined : values;
  }
  if (ts.isObjectLiteralExpression(node)) {
    const entries = node.properties.map((p): [string, unknown] | undefined =>
      ts.isPropertyAssignment(p) && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name))
        ? [p.name.text, literal(p.initializer)]
        : undefined,
    );

    return entries.some((e) => e === undefined || e[1] === undefined)
      ? undefined
      : Object.fromEntries(entries.filter((e): e is [string, unknown] => e !== undefined));
  }

  return undefined;
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** The expression of a statement: itself, or the value of its one declaration (`const layer = …`) */
const expressionOf = (statement: ts.Statement): ts.Expression | undefined => {
  if (ts.isExpressionStatement(statement)) return statement.expression;

  const [declaration, ...more] = ts.isVariableStatement(statement) ? statement.declarationList.declarations : [];

  return declaration && more.length === 0 ? declaration.initializer : undefined;
};

/** `map.<method>(…)`'s method and arguments, `await` or not, its value kept or not; undefined for another statement */
const mapCall = (statement: ts.Statement): { method: string; args: readonly ts.Expression[] } | undefined => {
  const value = expressionOf(statement);

  if (!value) return undefined;

  const expression = ts.isAwaitExpression(value) ? value.expression : value;

  if (
    !ts.isCallExpression(expression) ||
    !ts.isPropertyAccessExpression(expression.expression) ||
    !ts.isIdentifier(expression.expression.expression) ||
    expression.expression.expression.text !== 'map'
  ) {
    return undefined;
  }

  return { method: expression.expression.name.text, args: expression.arguments };
};

/** A region's place in a map's description: when it is one call of literals a description holds */
export const specOf = (code: string): BrickSpec | undefined => {
  const file = ts.createSourceFile('brick.ts', code, ts.ScriptTarget.ESNext, true);
  const [statement, ...rest] = file.statements;
  const call = statement && rest.length === 0 ? mapCall(statement) : undefined;
  const [first, second] = call?.args ?? [];

  if (!call || !first) return undefined;
  if ((call.method === 'add' || call.method === 'load') && call.args.length === 1) {
    const layer = literal(first);

    return isRecord(layer) && typeof layer.type === 'string' ? { layer } : undefined;
  }

  const type = LAYERS[call.method];

  if (type && call.args.length === 1) {
    const options = literal(first);

    return isRecord(options) ? { layer: { type, ...options } } : undefined;
  }
  if (call.method === 'addControl' && ts.isNewExpression(first) && ts.isIdentifier(first.expression)) {
    const type = CONTROLS[first.expression.text];
    const options = first.arguments?.[0] ? literal(first.arguments[0]) : {};
    const position = second ? literal(second) : undefined;

    if (!type || !isRecord(options) || (second && typeof position !== 'string')) return undefined;

    return { control: { type, ...(typeof position === 'string' ? { position } : {}), ...options } };
  }

  const key = SCENE[call.method];

  if (key && call.args.length === 1) {
    const value = literal(first);

    return value === undefined ? undefined : { scene: { [key]: value } };
  }
  if (CAMERA.has(call.method)) {
    const camera = literal(first);

    return isRecord(camera) ? { scene: camera } : undefined;
  }

  return undefined;
};

/** The names a file imports from isard's entries, with their entry: `{ GeoMap: 'isard', batiments3d: 'isard/…' }` */
const isardImports = (file: ts.SourceFile): Map<string, string> =>
  new Map(
    file.statements.flatMap((statement) => {
      if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier)) return [];

      const entry = statement.moduleSpecifier.text;
      const bindings = statement.importClause?.namedBindings;

      if (!/^isard(\/|$)/.test(entry) || !bindings || !ts.isNamedImports(bindings)) return [];

      return bindings.elements.map((e): [string, string] => [e.name.text, entry]);
    }),
  );

/** The identifiers a piece of code names */
const identifiers = (code: string): Set<string> => {
  const names = new Set<string>();
  const visit = (node: ts.Node): void => {
    if (ts.isIdentifier(node)) names.add(node.text);
    ts.forEachChild(node, visit);
  };

  visit(ts.createSourceFile('brick.ts', code, ts.ScriptTarget.ESNext, true));

  return names;
};

/** Lines without the indentation they share */
const dedent = (lines: string[]): string => {
  const indent = Math.min(...lines.filter((l) => l.trim()).map((l) => l.length - l.trimStart().length));

  return lines
    .map((l) => l.slice(Number.isFinite(indent) ? indent : 0))
    .join('\n')
    .trim();
};

/** The bricks of one example's code */
export const bricksOf = (slug: string, text: string): Brick[] => {
  const file = ts.createSourceFile('main.ts', text, ts.ScriptTarget.ESNext, true);
  const imported = isardImports(file);
  const lines = text.split('\n');

  return lines.flatMap((line, i) => {
    const open = OPEN.exec(line);

    if (!open) return [];

    const end = lines.findIndex((l, j) => j > i && CLOSE.test(l));

    if (end < 0) throw new Error(`examples/${slug}/main.ts:${i + 1}: a brick's region not closed`);

    const code = dedent(lines.slice(i + 1, end));
    const used = identifiers(code);
    const imports = [...imported]
      .filter(([name]) => used.has(name))
      .map(([name, entry]): string | readonly [string, string] => (entry === 'isard' ? name : [entry, name]));
    const spec = specOf(code);

    return [
      {
        group: open[1] ?? '',
        title: open[2] ?? '',
        code,
        example: slug,
        ...(imports.length > 0 ? { imports } : {}),
        ...(spec ? { spec } : {}),
      },
    ];
  });
};

/** Every example's bricks, the examples in their folders' order */
export const readBricks = (): Brick[] =>
  readdirSync(examples, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .flatMap((entry) => {
      try {
        return bricksOf(entry.name, readFileSync(join(examples, entry.name, 'main.ts'), 'utf8'));
      } catch (error) {
        if (error instanceof Error && 'code' in error && error.code === 'ENOENT') return [];
        throw error;
      }
    });
