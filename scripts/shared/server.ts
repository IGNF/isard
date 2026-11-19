/**
 * The local server the scripts open their pages on: the repository's files on 127.0.0.1 (on the IGN network, localhost
 * goes through the proxy), on a free port, never a path outside the folders it serves.
 */
import { join, normalize } from 'node:path';

/** A URL path prefix served from a folder of the repository: `['/viewer/', 'apps/viewer/dist/']` */
export type Mount = [prefix: string, folder: string];

/** A request's path, decoded, `..` at its start removed: it cannot leave the folder it is served from */
export const requestPath = (request: Request): string => {
  const raw = new URL(request.url).pathname;
  const decoded = (() => {
    try {
      return decodeURIComponent(raw);
    } catch {
      return raw;
    }
  })();

  return normalize(decoded).replace(/^(\.\.[/\\])+/, '');
};

export const notFound = () => new Response('Not found', { status: 404 });

/** The file at `path` (a folder's `index.html`), or a 404 */
export const fileResponse = async (path: string): Promise<Response> => {
  const file = Bun.file(path.endsWith('/') ? `${path}index.html` : path);

  return (await file.exists()) ? new Response(file) : notFound();
};

/**
 * Serves `root`: every path under it, or only those of `mounts` when given (each prefix from its folder). `route`
 * answers some paths first (a page made on the fly); undefined lets the files answer
 */
export const serveFiles = (
  root: string,
  { mounts, route }: { mounts?: Mount[]; route?: (path: string) => Response | undefined } = {},
) => {
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch: (request) => {
      const path = requestPath(request);
      const routed = route?.(path);

      if (routed) return routed;
      if (!mounts) return fileResponse(join(root, path));

      const mount = mounts.find(([prefix]) => path.startsWith(prefix));

      return mount ? fileResponse(join(root, mount[1], path.slice(mount[0].length))) : notFound();
    },
  });

  return { origin: `http://127.0.0.1:${server.port}`, stop: () => server.stop(true) };
};
