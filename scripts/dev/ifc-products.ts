/**
 * Writes `crates/domain/layers/data/ifc/products.txt`: the classes of products of each IFC schema web-ifc knows and
 * their attributes after the seven every product has, from the package's `ifc-schema.d.ts`. How `layers::city::ifc`
 * names an element's class and its attributes. Run again for a new schema or another web-ifc.
 *
 *   bun scripts/dev/ifc-products.ts <web-ifc package folder>   (`npm pack web-ifc@<version>`, unpacked)
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [folder] = process.argv.slice(2);

if (!folder) throw new Error('usage: bun scripts/dev/ifc-products.ts <web-ifc package folder>');

const { version }: { version: string } = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'));
/** The attributes every product starts with */
const PRODUCT = ['GlobalId', 'OwnerHistory', 'Name', 'Description', 'ObjectType', 'ObjectPlacement', 'Representation'];
const schemas = readFileSync(join(folder, 'ifc-schema.d.ts'), 'utf8');
const products = [`# Written by scripts/dev/ifc-products.ts from web-ifc ${version} (ifc-schema.d.ts): not to edit`];

for (const [, schema = '', body = ''] of schemas.matchAll(/export declare namespace (IFC\w+) \{([\s\S]*?)\n\}/g)) {
  products.push(`[${schema}]`);
  for (const [, name = '', fields = ''] of body.matchAll(
    /\n {4}class (Ifc\w+) extends \w+ \{\n([\s\S]*?)\n {8}constructor/g,
  )) {
    const names = [...fields.matchAll(/^ {8}(\w+): /gm)].map((m) => m[1]).filter((f) => f !== 'type');

    if (PRODUCT.every((p, i) => names[i] === p)) products.push([name, ...names.slice(7)].join(' '));
  }
}
if (products.length < 100)
  throw new Error(`${products.length} lines: the schemas are not written as this script reads them`);
writeFileSync(join(import.meta.dir, '../../crates/domain/layers/data/ifc/products.txt'), `${products.join('\n')}\n`);
