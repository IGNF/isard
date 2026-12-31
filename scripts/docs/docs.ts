/**
 * Copies the built examples into the documentation (docs/public/live): the site shows them live, each in its
 * frame, served next to the pages; the Python examples' snapshots with the notebook widget's script. Then writes the
 * examples' StackBlitz projects (docs/public/stackblitz, scripts/docs/stackblitz.ts) and what the sandbox runs them with
 * (docs/public/sandbox, scripts/docs/sandbox.ts).
 */
import { cpSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import './stackblitz.ts';
import './sandbox.ts';
import { writeSchema } from '../build/api/schema.ts';
import { refuseQuickBuild } from '../build/quick.ts';

refuseQuickBuild();

const root = join(import.meta.dir, '../..');
const target = join(root, 'docs/public/live');
rmSync(target, { recursive: true, force: true });
cpSync(join(root, 'examples'), target, {
  recursive: true,
  // The pages, their built scripts and the shared style; not the sources, the packages nor the local scratch pages
  filter: (source) =>
    !/node_modules|\.tsx?$|package\.json|tsconfig|README|\/zz-/.test(source.slice(root.length)) ||
    source.endsWith('.d.ts'),
});
// The Python examples' live pages replay their snapshot through the notebook widget's own script, on the isard this site
// serves (its sandbox's), not on the version published on jsDelivr: main may be ahead of it
const widget = readFileSync(join(root, 'packages/python/src/isard_map/static/widget.js'), 'utf8');
const onSite = widget.replace(/https:\/\/cdn\.jsdelivr\.net\/npm\/isard@[^/]+\/dist\//g, '../../../sandbox/isard/');

if (onSite === widget)
  throw new Error("widget.js: isard's address on jsDelivr not found, the live pages would keep it");
writeFileSync(join(target, 'python/live/widget.js'), onSite);
console.log(`examples copied to ${target}`);

writeSchema();
