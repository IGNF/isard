// Everything the page's engine exports to JavaScript is a contract with the SDK: moving the Rust that declares it from
// one file or crate to another must not add, drop or rename an export. The list, read from the `wasm_bindgen`
// attributes of the engine's sources (no build needed), is kept in tests/fixtures/engine-exports.txt, one export a line
// (`Engine.addRaster`, `circleRing`), sorted; after a deliberate change, write it again with
// `ENGINE_EXPORTS=write bun test scripts/test/engine-exports.test.ts` and review the diff. That the SDK calls only what
// is there, tsc checks against the built module's types.

import { expect, test } from 'bun:test';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..', '..');
const ENGINE_SOURCES = join(root, 'bindings/engine/src');
const FIXTURE = join(root, 'tests/fixtures/engine-exports.txt');

const rustFiles = (folder: string): string[] =>
  readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);

    if (entry.isDirectory()) return rustFiles(path);

    return entry.name.endsWith('.rs') ? [path] : [];
  });

/** An item with its attributes: `#[…]` (over several lines or not), then the line that declares it */
const ATTRIBUTES = String.raw`((?:[ \t]*#\[(?:[^\[\]]|\[[^\[\]]*\])*\]\n)*)`;
/** What rustfmt closes at the start of a line: a type or an `impl` with its body */
const BLOCK = new RegExp(String.raw`^${ATTRIBUTES}(?:pub )?(struct|enum|impl) (\w+)[^{(;\n]*\{\n([\s\S]*?)^\}`, 'gm');
/** A type without named fields: `pub struct FeatureLabels(…);`, over one line or several */
const TUPLE = new RegExp(String.raw`^${ATTRIBUTES}pub struct (\w+)[(;]`, 'gm');
const METHOD = new RegExp(String.raw`^${ATTRIBUTES}[ \t]+pub (?:const |async )*fn (\w+)`, 'gm');
const FIELD = new RegExp(String.raw`^${ATTRIBUTES}[ \t]+pub (\w+):`, 'gm');
const FUNCTION = new RegExp(String.raw`^${ATTRIBUTES}pub (?:const |async )*fn (\w+)`, 'gm');

const exported = (attributes: string) => /\bwasm_bindgen\b/.test(attributes);
/** The name JavaScript sees: the attributes' `js_name`, else the Rust one; none where the item is skipped, and a class's
 * constructor */
const jsName = (attributes: string, name: string): string[] => {
  if (/wasm_bindgen\([^)]*\bskip\b/.test(attributes)) return [];
  if (/wasm_bindgen\(constructor\)/.test(attributes)) return ['constructor'];

  return [/\bjs_name\s*=\s*"?([A-Za-z_$][\w$]*)"?/.exec(attributes)?.[1] ?? name];
};

/** The exports a Rust source declares: its functions, its types, their public fields and methods (`Type.name`) */
export const exportsOf = (text: string): string[] => {
  // Without its comments, whose examples declare nothing
  const source = text.replace(/^[ \t]*\/\/.*\n/gm, '');
  const blocks = [...source.matchAll(BLOCK)].flatMap(([, attributes = '', kind, type = '', body = '']) => {
    if (!exported(attributes)) return [];
    if (kind === 'enum') return jsName(attributes, type);

    const members = [...body.matchAll(kind === 'struct' ? FIELD : METHOD)].flatMap(([, own = '', name = '']) =>
      jsName(own, name).map((member) => `${type}.${member}`),
    );

    return kind === 'struct' ? [...jsName(attributes, type), ...members] : members;
  });
  const plain = [...source.matchAll(TUPLE), ...source.matchAll(FUNCTION)].flatMap(([, attributes = '', name = '']) =>
    exported(attributes) ? jsName(attributes, name) : [],
  );

  return [...blocks, ...plain];
};

test('an export is read with or without a name of its own, whatever stands between its attribute and it', () => {
  const source = `
#[wasm_bindgen]
pub struct Asks {
    #[wasm_bindgen(getter_with_clone)]
    pub load: Vec<u32>,
    held: u32,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// Draws a frame
    pub fn render(&mut self) -> bool {}
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = addRaster))]
    #[expect(
        clippy::too_many_arguments,
        reason = "its arguments are the API"
    )]
    pub fn add_raster(&mut self) {}
}

impl Engine {
    pub fn native_only(&self) {}
}

#[wasm_bindgen]
pub struct Labels(Vec<Label>);

#[wasm_bindgen]
impl Labels {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {}
}

#[wasm_bindgen(js_name = circleRing)]
#[must_use]
pub fn circle_ring() {}
`;

  expect(exportsOf(source)).toEqual([
    'Asks',
    'Asks.load',
    'Engine.render',
    'Engine.addRaster',
    'Labels.constructor',
    'Labels',
    'circleRing',
  ]);
});

test('the engine exports what its fixture lists, no more and no less', () => {
  // A method declared for the browser and natively is one export
  const names = [...new Set(rustFiles(ENGINE_SOURCES).flatMap((file) => exportsOf(readFileSync(file, 'utf8'))))].sort();

  if (process.env.ENGINE_EXPORTS === 'write') writeFileSync(FIXTURE, `${names.join('\n')}\n`);

  expect(names).toEqual(readFileSync(FIXTURE, 'utf8').trimEnd().split('\n'));
});
