/**
 * The sandbox's run, without its editor: an example's modules (compiled to JavaScript) given to a page of their own,
 * as the site's copy of the example serves it (`live/`), and the link that carries the code changed
 */

/** An example as the sandbox opens it (docs/public/sandbox/examples/<slug>.<version>.json, scripts/docs/sandbox.ts) */
export interface SandboxProject {
  title: string;
  /** Its script, a path of `examples/` (`basic/main.ts`) */
  entry: string;
  /** Its page (`index.html`) */
  page: string;
  /** The TypeScript files it imports, its script among them, by their path in `examples/` */
  files: Record<string, string>;
}

export const isSandboxProject = (value: unknown): value is SandboxProject =>
  typeof value === 'object' &&
  value !== null &&
  typeof Reflect.get(value, 'entry') === 'string' &&
  typeof Reflect.get(value, 'page') === 'string' &&
  typeof Reflect.get(value, 'files') === 'object';

/**
 * A module's relative imports (`from '../shared/page.ts'`, `import('./x.ts')`) made absolute, from where its file
 * lies (`url`): its own URL is a `blob:` one, against which nothing relative resolves; the import map gives each
 * absolute URL its module
 */
export const absoluteImports = (code: string, url: string): string =>
  code.replace(
    /(\bfrom\s*|\bimport\s*\(?\s*)(['"])(\.{1,2}\/[^'"]+)\2/g,
    (_, lead: string, quote: string, path: string) => `${lead}${quote}${new URL(path, url).href}${quote}`,
  );

/** What the page tells the sandbox: its errors, its console's warnings and errors */
export interface SandboxMessage {
  sandbox: true;
  level: 'error' | 'warn';
  text: string;
}

export const isSandboxMessage = (value: unknown): value is SandboxMessage =>
  typeof value === 'object' &&
  value !== null &&
  Reflect.get(value, 'sandbox') === true &&
  typeof Reflect.get(value, 'text') === 'string';

/** Run first in the page: its failures and its console's warnings and errors sent to the sandbox */
const REPORTER = `<script>
(() => {
  const send = (level, parts) => parent.postMessage({ sandbox: true, level, text: parts.map((p) => p instanceof Error ? (p.stack || p.message) : typeof p === 'string' ? p : (() => { try { return JSON.stringify(p); } catch { return String(p); } })()).join(' ') }, '*');
  addEventListener('error', (e) => send('error', [e.error ?? e.message]));
  addEventListener('unhandledrejection', (e) => send('error', [e.reason]));
  for (const level of ['error', 'warn']) {
    const original = console[level].bind(console);
    console[level] = (...parts) => { send(level, parts); original(...parts); };
  }
})();
</script>`;

/**
 * The page of a run: the example's page, its own script left out, its relative URLs (styles, data) read from the
 * site's copy of the example (`base`), the import map (the package's entry points and each module of the example),
 * then its script
 */
export const runPage = (page: string, base: string, imports: Record<string, string>, entry: string): string => {
  const head = `<base href="${base}">\n${REPORTER}\n<script type="importmap">${JSON.stringify({ imports })}</script>`;
  const withoutScript = page.replace(/<script\b[^>]*\bsrc="[^"]*\/dist\/[^"]*"[^>]*>\s*<\/script>/g, '');
  const withHead = /<head[^>]*>/i.test(withoutScript)
    ? withoutScript.replace(/<head[^>]*>/i, (tag) => `${tag}\n${head}`)
    : `${head}\n${withoutScript}`;
  const run = `<script type="module">import ${JSON.stringify(entry)};</script>`;

  return /<\/body>/i.test(withHead) ? withHead.replace(/<\/body>/i, `${run}\n</body>`) : `${withHead}\n${run}`;
};

/** Bytes as base64url (no padding), for an address */
const toBase64Url = (bytes: Uint8Array): string => {
  let binary = '';

  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));

  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
};

const fromBase64Url = (text: string): Uint8Array =>
  Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));

/** Files changed, compressed (deflate) for a link's address */
export const encodeFiles = async (files: Record<string, string>): Promise<string> => {
  const stream = new Blob([JSON.stringify(files)]).stream().pipeThrough(new CompressionStream('deflate-raw'));

  return toBase64Url(new Uint8Array(await new Response(stream).arrayBuffer()));
};

/** The files a link carries; undefined when it carries none that can be read */
export const decodeFiles = async (code: string): Promise<Record<string, string> | undefined> => {
  try {
    const stream = new Blob([fromBase64Url(code)]).stream().pipeThrough(new DecompressionStream('deflate-raw'));
    const files: unknown = JSON.parse(await new Response(stream).text());

    if (typeof files !== 'object' || files === null) return undefined;

    return Object.fromEntries(
      Object.entries(files).filter((entry): entry is [string, string] => typeof entry[1] === 'string'),
    );
  } catch {
    return undefined;
  }
};

/** What the page of a Python run and the sandbox tell each other: the widget's messages and traits */
export interface PythonMessage {
  sandboxPython: 'send' | 'set' | 'msg' | 'trait';
  message?: unknown;
  name?: string;
  value?: unknown;
}

export const isPythonMessage = (value: unknown): value is PythonMessage =>
  typeof value === 'object' && value !== null && typeof Reflect.get(value, 'sandboxPython') === 'string';

/**
 * The page of a Python run: the notebook widget's own script (`widget`) given a model whose traits are the map's
 * (`state`), its messages and the traits it sets sent to the sandbox, and the Python's messages and traits received
 * from it, as a notebook's kernel would
 */
export const pythonPage = (widget: string, state: Record<string, unknown>): string => `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <style>html, body { margin: 0; height: 100%; background: #f2f0eb; } #map { height: 100%; }</style>
    ${REPORTER}
  </head>
  <body>
    <div id="map"></div>
    <script type="module">
      import widget from ${JSON.stringify(widget)};

      const state = ${JSON.stringify(state).replaceAll('</', '<\\/')};
      const listeners = new Map();
      const emit = (event, ...args) => (listeners.get(event) ?? []).forEach((callback) => callback(...args));
      const model = {
        get: (name) => state[name],
        set: (name, value) => {
          state[name] = value;
          parent.postMessage({ sandboxPython: 'set', name, value }, '*');
        },
        save_changes: () => undefined,
        on: (event, callback) => listeners.set(event, [...(listeners.get(event) ?? []), callback]),
        off: (event, callback) => listeners.set(event, (listeners.get(event) ?? []).filter((c) => c !== callback)),
        send: (message) => parent.postMessage({ sandboxPython: 'send', message }, '*'),
      };

      addEventListener('message', ({ source, data }) => {
        if (source !== parent || !data || typeof data.sandboxPython !== 'string') return;
        if (data.sandboxPython === 'msg') emit('msg:custom', data.message);
        if (data.sandboxPython === 'trait') {
          state[data.name] = data.value;
          emit('change:' + data.name);
        }
      });
      widget.render({ model, el: document.getElementById('map') });
    </script>
  </body>
</html>
`;
