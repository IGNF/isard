/**
 * Copies the built examples into the documentation (docs/public/live): the site shows them live, each in its
 * frame, served next to the pages; the Python examples' snapshots with the notebook widget's script. Then writes the
 * examples' StackBlitz projects (docs/public/stackblitz, scripts/docs/stackblitz.ts) and what the sandbox runs them with
 * (docs/public/sandbox, scripts/docs/sandbox.ts).
 */
import { copyFileSync, cpSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import './stackblitz.ts';
import './sandbox.ts';
import { writeSchema } from '../build/api/schema.ts';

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
// The Python examples' live pages replay their snapshot through the notebook widget's own script
copyFileSync(join(root, 'packages/python/src/isard_map/static/widget.js'), join(target, 'python/live/widget.js'));
console.log(`examples copied to ${target}`);

writeSchema();
