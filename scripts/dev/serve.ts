/**
 * Serves the demo on http://127.0.0.1:5180 (PORT to change it), the benchmark on /bench/ and the examples on
 * /examples/. Ctrl+C stops it.
 */
import { join } from 'node:path';
import { ISOLATED, proxy } from '../perf/bench-server.ts';
import { serveFiles } from '../shared/server.ts';

const { origin } = serveFiles(join(import.meta.dir, '../..'), {
  port: Number(process.env.PORT ?? 5180),
  // The demo last: everything else
  mounts: [
    ['/bench/', 'apps/bench/'],
    ['/examples/', 'examples/'],
    ['/', 'apps/demo/'],
  ],
  route: proxy,
  // Checked again each time: a worker or a module of the last build, never one the browser kept from an older one
  headers: (path) => ({ 'Cache-Control': 'no-cache', ...(path.startsWith('/bench/') ? ISOLATED : {}) }),
});

console.log(`demo: ${origin}/, examples: ${origin}/examples/`);
