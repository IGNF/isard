/**
 * The visual tests' server: the examples, the viewer's build and the data it is given, and the Python versions'
 * pages (the replaying page made here, its script, the notebook widget's, each one's state).
 */
import { join } from 'node:path';
import { serveFiles } from '../../shared/server.ts';
import { pythonStates, root } from './options.ts';

/** The page replaying a Python version's state, as the documentation's (examples/python/live/<slug>/index.html) */
const PYTHON_PAGE =
  '<!doctype html><html><head><meta charset="utf-8"><style>html, body { margin: 0; height: 100%; }</style></head>' +
  '<body><div id="map"></div><script type="module" src="../replay.js"></script></body></html>';

const pythonRoute = (path: string): Response | undefined => {
  const state = /^\/python-live\/([a-z0-9-]+)\/state\.json$/.exec(path);

  if (/^\/python-live\/([a-z0-9-]+)\/(index\.html)?$/.test(path)) {
    return new Response(PYTHON_PAGE, { headers: { 'Content-Type': 'text/html' } });
  }
  if (path === '/python-live/replay.js') return new Response(Bun.file(join(root, 'examples/python/live/replay.js')));
  if (path === '/python-live/widget.js') {
    return new Response(Bun.file(join(root, 'packages/python/src/isard_map/static/widget.js')));
  }

  return state ? new Response(Bun.file(join(pythonStates, `${state[1]}.json`))) : undefined;
};

export const serveTests = () =>
  serveFiles(root, {
    mounts: [
      ['/examples/', 'examples/'],
      ['/viewer/', 'apps/viewer/dist/'],
      ['/data/', 'tests/visual/data/'],
    ],
    route: pythonRoute,
  });
