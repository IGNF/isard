/**
 * The local server the scripts open their pages on: the repository's files on 127.0.0.1 (on the IGN network, localhost
 * goes through the proxy), on a free port, never a path outside the folders it serves.
 */
import { join, normalize } from 'node:path';

/** A URL path prefix served from a folder of the repository: `['/viewer/', 'apps/viewer/dist/']` */
export type Mount = [prefix: string, folder: string];

/** A part of a URL decoded, or as it is when it is not an encoding (`%zz`) */
export const decoded = (part: string): string => {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
};

/** A request's path, decoded, `..` at its start removed: it cannot leave the folder it is served from */
export const requestPath = (request: Request): string =>
  normalize(decoded(new URL(request.url).pathname)).replace(/^(\.\.[/\\])+/, '');

export const notFound = () => new Response('Not found', { status: 404 });

/** The file at `path` (a folder's `index.html`), or a 404 */
export const fileResponse = async (path: string, headers: Record<string, string> = {}): Promise<Response> => {
  const file = Bun.file(path.endsWith('/') ? `${path}index.html` : path);

  return (await file.exists()) ? new Response(file, { headers }) : notFound();
};

export interface ServeOptions {
  /** Only these paths, each prefix from its folder, the first that matches (every path under the root otherwise) */
  mounts?: Mount[];
  /** Answers some paths first (a page made on the fly, another server's file); undefined lets the files answer */
  route?: (path: string) => Response | undefined | Promise<Response | undefined>;
  /** What a file is sent with */
  headers?: (path: string) => Record<string, string>;
  /** Any free port by default */
  port?: number;
}

/** Serves the files of `root` */
export const serveFiles = (root: string, { mounts, route, headers = () => ({}), port = 0 }: ServeOptions = {}) => {
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port,
    // A routed answer may wait for another server's
    idleTimeout: 60,
    fetch: async (request) => {
      const path = requestPath(request);
      const routed = await route?.(path);

      if (routed) return routed;
      if (!mounts) return fileResponse(join(root, path), headers(path));

      const mount = mounts.find(([prefix]) => path.startsWith(prefix));

      return mount ? fileResponse(join(root, mount[1], path.slice(mount[0].length)), headers(path)) : notFound();
    },
  });

  return { origin: `http://127.0.0.1:${server.port}`, stop: () => server.stop(true) };
};
