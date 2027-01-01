/**
 * The public surface of the `isard` package, read from its sources by the TypeScript compiler and frozen in
 * `tests/fixtures/public-surface.json`: for each entry of the package (`isard`, `isard/react`, `isard/element`…) every
 * exported name with its type, a class or an interface member by member; the package's subpaths; `<isard-map>`'s
 * attributes. The test beside it (`public-surface.test.ts`) fails when the sources no longer give the file: a change of
 * the public API is then either a mistake, or made on purpose and recorded by running this again.
 *
 *   bun scripts/test/public-surface.ts           (writes the file; --check: fail if it is not current)
 *
 * The generated files (`src/generated/`) are read as the hand-written ones: run `bun run api` first. Documentation is
 * not part of the surface, nor the order of the members, nor the file a name is declared in: moving a type from a
 * hand-written file to a generated one changes nothing here, which is what the file is for (hand-written TypeScript may
 * be replaced by generated code, the surface kept). Python's surface is frozen the same way by
 * `packages/python/tests/test_surface.py`.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import ts from 'typescript';
import { fileOf, isEmbedded, MODULES } from '../build/modules.ts';

const ROOT = join(import.meta.dir, '../..');
const PACKAGE = join(ROOT, 'packages/typescript');
export const FIXTURE = join(ROOT, 'tests/fixtures/public-surface.json');

/** A name's members (a class's, an interface's), or its type in one line */
export type Entry = string | Record<string, string>;

export interface Surface {
  about: string;
  /** The package's subpaths (`exports` of its `package.json`) */
  subpaths: string[];
  /** `<isard-map>`'s attributes */
  attributes: string[];
  /** Each entry's exported names */
  entries: Record<string, Record<string, Entry>>;
}

const ABOUT =
  'The public surface of the isard package (names, types, members; no documentation), written by ' +
  'scripts/test/public-surface.ts from the sources: never edited by hand. A difference is an API change: run the ' +
  'script again when it is meant, and say it in the CHANGELOG.';

const FORMAT =
  ts.TypeFormatFlags.NoTruncation |
  ts.TypeFormatFlags.WriteArrayAsGenericType |
  ts.TypeFormatFlags.UseAliasDefinedOutsideCurrentScope;

const printer = ts.createPrinter({ removeComments: true });

/** A type as its source writes it, on one line and without its comments */
const printed = (node: ts.Node): string =>
  printer.printNode(ts.EmitHint.Unspecified, node, node.getSourceFile()).replace(/\s+/g, ' ');

type FunctionLike = ts.SignatureDeclaration | ts.ArrowFunction | ts.FunctionExpression;

/**
 * Types are taken as the source writes them wherever it does, and from the compiler only where they are inferred: the
 * compiler lists a union's members in the order it met them, which changes with any file read earlier.
 */
const signatureText = (checker: ts.TypeChecker, fn: FunctionLike): string => {
  const generics = fn.typeParameters ? `<${fn.typeParameters.map(printed).join(', ')}>` : '';
  const parameters = fn.parameters.map((p) => {
    const type = p.type ? printed(p.type) : checker.typeToString(checker.getTypeAtLocation(p), undefined, FORMAT);
    const optional = p.questionToken || p.initializer ? '?' : '';

    return `${p.dotDotDotToken ? '...' : ''}${printed(p.name)}${optional}: ${type}`;
  });
  const signature = checker.getSignatureFromDeclaration(fn as ts.SignatureDeclaration);
  const inferred = signature ? checker.getReturnTypeOfSignature(signature) : checker.getUnknownType();
  const returned = fn.type ? printed(fn.type) : checker.typeToString(inferred, undefined, FORMAT);

  return `${generics}(${parameters.join(', ')}) => ${returned}`;
};

const isFunction = (node: ts.Node | undefined): node is ts.ArrowFunction | ts.FunctionExpression =>
  node !== undefined && (ts.isArrowFunction(node) || ts.isFunctionExpression(node));

/** A declaration's type as written, undefined where the source leaves it to the compiler */
const declaredText = (checker: ts.TypeChecker, d: ts.Declaration): string | undefined => {
  if (ts.isMethodSignature(d) || ts.isMethodDeclaration(d) || ts.isFunctionDeclaration(d))
    return signatureText(checker, d);
  if (ts.isGetAccessorDeclaration(d)) return d.type ? printed(d.type) : undefined;
  if (ts.isPropertySignature(d)) return d.type ? printed(d.type) : undefined;
  if (ts.isPropertyDeclaration(d) || ts.isVariableDeclaration(d) || ts.isParameter(d)) {
    if (d.type) return printed(d.type);
    if (isFunction(d.initializer)) return signatureText(checker, d.initializer);
  }

  return undefined;
};

/** A symbol's type: as its declarations write it (its overloads joined), else as the compiler infers it */
const typeText = (checker: ts.TypeChecker, symbol: ts.Symbol): string => {
  const declarations = (symbol.declarations ?? []).filter((d) => !ts.isSetAccessorDeclaration(d));
  const texts = declarations.map((d) => declaredText(checker, d));

  return texts.length > 0 && texts.every((t) => t !== undefined)
    ? texts.join(' & ')
    : checker.typeToString(checker.getTypeOfSymbol(symbol), undefined, FORMAT);
};

const sorted = <T>(record: Record<string, T>): Record<string, T> =>
  Object.fromEntries(Object.entries(record).sort(([a], [b]) => (a < b ? -1 : 1)));

/** The entries of the package and their source files: its `exports` with a source, and the Vite plugin's types */
const entryFiles = (): { subpaths: string[]; files: Record<string, string> } => {
  const manifest: { name: string; exports: Record<string, string | Record<string, string>> } = JSON.parse(
    readFileSync(join(PACKAGE, 'package.json'), 'utf8'),
  );
  const files: Record<string, string> = {};

  for (const [subpath, target] of Object.entries(manifest.exports)) {
    if (typeof target === 'string') continue;
    const source = target['isard-source'] ?? (target.types?.endsWith('.d.ts') ? target.types : undefined);

    if (source) files[join(manifest.name, subpath)] = join(PACKAGE, source);
  }

  // The modules' pattern said file by file: a module's name is a URL applications serve, a rename breaks them
  const subpaths = Object.keys(manifest.exports).flatMap((subpath) =>
    subpath === './*_bg.wasm'
      ? MODULES.filter((module) => !isEmbedded(module)).map((module) => `./${fileOf(module)}`)
      : [subpath],
  );

  return { subpaths: subpaths.sort(), files };
};

const program = (files: string[]): ts.Program => {
  const path = join(PACKAGE, 'tsconfig.json');
  const config = ts.parseJsonConfigFileContent(ts.readConfigFile(path, ts.sys.readFile).config, ts.sys, dirname(path));

  return ts.createProgram(files, { ...config.options, noEmit: true });
};

/** Whether a symbol is declared in the repository (not in the DOM's or a dependency's types) */
const own = (symbol: ts.Symbol): boolean =>
  (symbol.declarations ?? []).some((d) => {
    const file = relative(ROOT, d.getSourceFile().fileName);

    return !file.startsWith('..') && !file.includes('node_modules');
  });

const modifiersOf = (symbol: ts.Symbol): ts.ModifierFlags =>
  (symbol.declarations ?? []).reduce((flags, d) => flags | ts.getCombinedModifierFlags(d), ts.ModifierFlags.None);

/** The members of a class's or an interface's type declared in the repository: `name` (with `?`) and their type */
const membersOf = (checker: ts.TypeChecker, type: ts.Type, prefix = ''): Record<string, string> => {
  const members: Record<string, string> = {};

  for (const member of checker.getPropertiesOfType(type)) {
    const flags = modifiersOf(member);

    if (!own(member) || flags & ts.ModifierFlags.Private || member.name.startsWith('#') || member.name === 'prototype')
      continue;
    const words = [
      prefix,
      flags & ts.ModifierFlags.Protected ? 'protected ' : '',
      flags & ts.ModifierFlags.Readonly ? 'readonly ' : '',
    ].join('');
    const optional = member.flags & ts.SymbolFlags.Optional ? '?' : '';

    members[`${words}${member.name}${optional}`] = typeText(checker, member);
  }
  for (const [kind, name] of [
    [ts.SignatureKind.Call, '()'],
    [ts.SignatureKind.Construct, 'new'],
  ] as const) {
    const signatures = checker
      .getSignaturesOfType(type, kind)
      .map((s) => checker.signatureToString(s, undefined, FORMAT, kind));

    if (signatures.length > 0) members[`${prefix}${name}`] = signatures.join(' & ');
  }
  for (const index of checker.getIndexInfosOfType(type))
    members[`${prefix}[${checker.typeToString(index.keyType)}]`] = checker.typeToString(index.type, undefined, FORMAT);

  return members;
};

const parametersOf = (declaration: ts.Declaration | undefined): string => {
  const parameters =
    declaration &&
    (ts.isClassLike(declaration) || ts.isInterfaceDeclaration(declaration) || ts.isTypeAliasDeclaration(declaration))
      ? declaration.typeParameters
      : undefined;

  return parameters ? `<${parameters.map((p) => p.getText().replace(/\s+/g, ' ')).join(', ')}>` : '';
};

/** An exported name as the surface records it */
const entryOf = (checker: ts.TypeChecker, exported: ts.Symbol): Entry => {
  const typeOnly = (exported.declarations ?? []).some(
    (d) => ts.isExportSpecifier(d) && (d.isTypeOnly || d.parent.parent.isTypeOnly),
  );
  const symbol = exported.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported;
  const declaration = symbol.declarations?.[0];
  const generics = parametersOf(declaration);

  if (symbol.flags & ts.SymbolFlags.Class) {
    const kind = `${typeOnly ? 'type of the ' : ''}class${generics}`;

    return sorted({
      '': kind,
      ...membersOf(checker, checker.getDeclaredTypeOfSymbol(symbol)),
      ...(typeOnly ? {} : membersOf(checker, checker.getTypeOfSymbol(symbol), 'static ')),
    });
  }
  if (symbol.flags & ts.SymbolFlags.Interface)
    return sorted({ '': `interface${generics}`, ...membersOf(checker, checker.getDeclaredTypeOfSymbol(symbol)) });
  if (symbol.flags & ts.SymbolFlags.TypeAlias && declaration && ts.isTypeAliasDeclaration(declaration)) {
    return `type${generics} = ${printed(declaration.type)}`;
  }
  return `${symbol.flags & ts.SymbolFlags.Function ? 'function' : 'const'}: ${typeText(checker, symbol)}`;
};

/** The properties a component takes when their type is not itself exported by the entry (React's components) */
const unexportedProps = (checker: ts.TypeChecker, exported: ts.Symbol[]): Record<string, Entry> => {
  const names = new Set(exported.map((e) => e.name));
  const found: Record<string, Entry> = {};

  for (const e of exported) {
    const symbol = e.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(e) : e;

    if (!(symbol.flags & (ts.SymbolFlags.Function | ts.SymbolFlags.Variable))) continue;
    for (const signature of checker.getSignaturesOfType(checker.getTypeOfSymbol(symbol), ts.SignatureKind.Call)) {
      for (const parameter of signature.getParameters()) {
        const type = checker.getTypeOfSymbol(parameter);
        const named = type.aliasSymbol ?? type.getSymbol();

        if (!named || names.has(named.name) || !own(named) || named.name.startsWith('__')) continue;
        if (!(named.flags & (ts.SymbolFlags.Interface | ts.SymbolFlags.TypeAlias))) continue;
        found[`${e.name}(${parameter.name}: ${named.name})`] = sorted(membersOf(checker, type));
      }
    }
  }

  return found;
};

/** The keys of `ATTRIBUTES` (`generated/element.ts`, generated): what `observedAttributes` lists */
const attributesOf = (checker: ts.TypeChecker, source: ts.SourceFile): string[] => {
  const table = source.statements
    .filter(ts.isVariableStatement)
    .flatMap((s) => [...s.declarationList.declarations])
    .find((d) => d.name.getText() === 'ATTRIBUTES');

  if (!table)
    throw new Error('generated/element.ts no longer has its ATTRIBUTES table: say here where the attributes are');

  return checker
    .getPropertiesOfType(checker.getTypeAtLocation(table))
    .map((p) => p.name)
    .sort();
};

export const surface = (): Surface => {
  const { subpaths, files } = entryFiles();
  const built = program(Object.values(files));
  const checker = built.getTypeChecker();
  const entries: Record<string, Record<string, Entry>> = {};
  const sourceOf = (file: string): ts.SourceFile => {
    const source = built.getSourceFile(file);

    if (!source) throw new Error(`${file} is not in the program`);

    return source;
  };

  for (const [entry, file] of Object.entries(files)) {
    const module = checker.getSymbolAtLocation(sourceOf(file));
    const exported = module ? checker.getExportsOfModule(module) : [];

    entries[entry] = sorted({
      ...Object.fromEntries(exported.map((e) => [e.name, entryOf(checker, e)])),
      ...unexportedProps(checker, exported),
    });
  }

  return {
    about: ABOUT,
    subpaths,
    attributes: attributesOf(checker, sourceOf(join(PACKAGE, 'src/generated/element.ts'))),
    entries,
  };
};

export const written = (s: Surface): string => `${JSON.stringify(s, null, 2)}\n`;

/** What differs between the recorded surface and the sources', one line each: `isard: GeoMap.setZoom changed` */
export const differences = (recorded: Surface, current: Surface): string[] => {
  const lines: string[] = [];
  const lists = (what: string, before: string[], after: string[]): void => {
    for (const name of before) if (!after.includes(name)) lines.push(`${what} ${name}: removed`);
    for (const name of after) if (!before.includes(name)) lines.push(`${what} ${name}: added`);
  };
  const members = (where: string, before: Record<string, string>, after: Record<string, string>): void => {
    for (const [name, type] of Object.entries(before)) {
      if (!(name in after)) lines.push(`${where}${name}: removed`);
      else if (after[name] !== type) lines.push(`${where}${name}: was ${type}, is ${after[name]}`);
    }
    for (const name of Object.keys(after)) if (!(name in before)) lines.push(`${where}${name}: added`);
  };

  lists('subpath', recorded.subpaths, current.subpaths);
  lists('<isard-map> attribute', recorded.attributes, current.attributes);
  for (const entry of new Set([...Object.keys(recorded.entries), ...Object.keys(current.entries)])) {
    const before = recorded.entries[entry] ?? {};
    const after = current.entries[entry] ?? {};

    for (const name of new Set([...Object.keys(before), ...Object.keys(after)])) {
      const [was, is] = [before[name], after[name]];
      const where = `${entry}: ${name}`;

      if (was === undefined) lines.push(`${where}: added`);
      else if (is === undefined) lines.push(`${where}: removed`);
      else if (typeof was === 'string' || typeof is === 'string') {
        if (JSON.stringify(was) !== JSON.stringify(is))
          lines.push(`${where}: was ${JSON.stringify(was)}, is ${JSON.stringify(is)}`);
      } else members(`${where}.`, was, is);
    }
  }

  return lines;
};

export const recorded = (): Surface => JSON.parse(readFileSync(FIXTURE, 'utf8'));

if (import.meta.main) {
  const current = surface();

  if (process.argv.includes('--check')) {
    const found = differences(recorded(), current);

    if (found.length > 0) {
      console.error(`The public surface changed (${found.length}):\n${found.join('\n')}`);
      process.exit(1);
    }
  } else {
    writeFileSync(FIXTURE, written(current));
    const names = Object.values(current.entries).reduce((n, e) => n + Object.keys(e).length, 0);

    console.log(`${relative(ROOT, FIXTURE)}: ${Object.keys(current.entries).length} entries, ${names} names`);
  }
}
