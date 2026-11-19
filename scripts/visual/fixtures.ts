/**
 * The network of the visual tests: every request a page or its workers make, answered from the recorded fixtures
 * (tests/visual/fixtures: `manifest.json` and a gzipped body per request), or recorded first (`--record`). A request
 * without fixture is answered 404 and reported, without failing: how many tiles past the screen's edge a map asks for
 * depends on timing, only the pixels decide.
 *
 * Requests are intercepted with the Fetch domain of the BROWSER target: it sees the requests of the page's workers too
 * (tiles, glyphs, sprites are fetched in workers), which puppeteer's page.setRequestInterception does not. Each
 * browser has its own interception and its own `Traffic`: the tests run one page at a time in each browser.
 */
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Browser, CDPSession, Protocol } from 'puppeteer-core';

/** A recorded answer: the URL, the range asked for (point clouds, part of its key), the status and the type */
interface Fixture {
  url: string;
  range?: string;
  status: number;
  type: string;
}

/** Attempts at a URL the server turns away for too many requests (HTTP 429, the Géoplateforme past 10 a second) */
const BUSY_ATTEMPTS = 6;

/** What a browser's current page asked for and was answered */
export interface Traffic {
  /** Requests not answered yet */
  pending: number;
  /** When a request was last asked for or answered (ms) */
  lastActivity: number;
  /** Every URL asked for */
  asked: Set<string>;
  /** The URLs without fixture, answered 404 */
  missing: Set<string>;
  /** The requests answered from the fixtures, and their bytes */
  requests: number;
  bytes: number;
}

/** A browser's traffic, cleared before each page */
export const clear = (traffic: Traffic) => {
  traffic.pending = 0;
  traffic.lastActivity = Date.now();
  traffic.asked.clear();
  traffic.missing.clear();
  traffic.requests = 0;
  traffic.bytes = 0;
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** The recorded fixtures, read once; with `record`, the requests not recorded yet fetched and stored */
export const fixtures = (dir: string, record: boolean) => {
  const manifestPath = join(dir, 'manifest.json');
  const manifest: Record<string, Fixture> = existsSync(manifestPath)
    ? JSON.parse(readFileSync(manifestPath, 'utf8'))
    : {};
  /** The fixtures asked for during the run */
  const used = new Set<string>();
  const key = (url: string) => createHash('sha256').update(url).digest('hex').slice(0, 20);
  const bodyPath = (h: string) => join(dir, `${h}.gz`);

  mkdirSync(dir, { recursive: true });

  /** Fetches the real URL and stores it */
  const recordOne = async (h: string, url: string, range: string | undefined) => {
    const headers: Record<string, string> = {
      'User-Agent': 'isard-visual-tests',
      // A range uncompressed, as a browser asks for it (a CDN's brotli of a range does not decode)
      ...(range ? { Range: range, 'Accept-Encoding': 'identity' } : {}),
    };
    let response = await fetch(url, { headers });

    for (let attempt = 1; response.status === 429 && attempt < BUSY_ATTEMPTS; attempt += 1) {
      await sleep(1000 * attempt);
      response = await fetch(url, { headers });
    }
    writeFileSync(bodyPath(h), Bun.gzipSync(Buffer.from(await response.arrayBuffer()), { level: 9 }));
    manifest[h] = {
      url,
      ...(range ? { range } : {}),
      status: response.status,
      type: response.headers.get('content-type') ?? 'application/octet-stream',
    };
  };

  return {
    /** The fixture of a request, recorded first with `record`; none without one */
    find: async (url: string, range: string | undefined): Promise<{ fixture: Fixture; body: Buffer } | undefined> => {
      const h = key(range ? `${url}#${range}` : url);

      used.add(h);
      if (record && !manifest[h]) await recordOne(h, url, range).catch((e) => console.warn(`  ${url}: ${e}`));

      const fixture = manifest[h];

      return fixture && existsSync(bodyPath(h))
        ? { fixture, body: Buffer.from(Bun.gunzipSync(readFileSync(bodyPath(h)))) }
        : undefined;
    },
    /** After a recording: the manifest written, sorted; with `everything`, the fixtures no request asked for removed */
    save: (everything: boolean) => {
      if (everything) {
        Object.keys(manifest)
          .filter((h) => !used.has(h))
          .forEach((h) => {
            delete manifest[h];
            rmSync(bodyPath(h), { force: true });
          });
      }

      const sorted = Object.fromEntries(Object.entries(manifest).sort(([, x], [, y]) => x.url.localeCompare(y.url)));

      writeFileSync(manifestPath, `${JSON.stringify(sorted, null, 2)}\n`);
    },
  };
};

export type Fixtures = ReturnType<typeof fixtures>;

/**
 * Every request of `browser` (its pages and their workers) answered: the tests' own server (`origin`) and data/blob
 * URLs let through, isard from jsDelivr (the Python and React Native pages) answered by the local build (`dist`), any
 * other from the fixtures. Its traffic, counted
 */
export const intercept = async (browser: Browser, origin: string, dist: string, store: Fixtures): Promise<Traffic> => {
  const session: CDPSession = await browser.target().createCDPSession();
  const traffic: Traffic = {
    pending: 0,
    lastActivity: Date.now(),
    asked: new Set(),
    missing: new Set(),
    requests: 0,
    bytes: 0,
  };
  const cors = [
    { name: 'Access-Control-Allow-Origin', value: '*' },
    { name: 'Access-Control-Allow-Headers', value: '*' },
  ];
  const fulfill = (requestId: string, responseCode: number, headers: Protocol.Fetch.HeaderEntry[], body: Buffer) =>
    session.send('Fetch.fulfillRequest', {
      requestId,
      responseCode,
      responseHeaders: [...cors, ...headers],
      body: body.toString('base64'),
    });
  const answer = async ({ requestId, request }: Protocol.Fetch.RequestPausedEvent) => {
    if (request.method === 'OPTIONS') return fulfill(requestId, 204, [], Buffer.alloc(0));

    const found = await store.find(request.url, request.headers.Range ?? request.headers.range);

    if (!found) {
      traffic.missing.add(request.url);

      return fulfill(requestId, 404, [], Buffer.alloc(0));
    }
    traffic.requests++;
    traffic.bytes += found.body.length;

    return fulfill(requestId, found.fixture.status, [{ name: 'Content-Type', value: found.fixture.type }], found.body);
  };

  session.on('Fetch.requestPaused', (event: Protocol.Fetch.RequestPausedEvent) => {
    const { requestId, request } = event;
    const isard = /^https:\/\/cdn\.jsdelivr\.net\/npm\/isard@[^/]+\/dist\/(.+)$/.exec(request.url)?.[1];

    traffic.asked.add(request.url);
    if (isard) {
      const file = join(dist, isard.split('?')[0] ?? '');
      const type = file.endsWith('.wasm') ? 'application/wasm' : 'text/javascript';
      const found = existsSync(file);

      fulfill(
        requestId,
        found ? 200 : 404,
        [{ name: 'Content-Type', value: type }],
        found ? readFileSync(file) : Buffer.alloc(0),
      ).catch(() => {});

      return;
    }
    if (request.url.startsWith(origin) || request.url.startsWith('data:') || request.url.startsWith('blob:')) {
      session.send('Fetch.continueRequest', { requestId }).catch(() => {});

      return;
    }
    traffic.pending++;
    traffic.lastActivity = Date.now();
    answer(event)
      .catch((e) => console.warn(`  ${request.url}: ${e}`))
      .finally(() => {
        traffic.pending--;
        traffic.lastActivity = Date.now();
      });
  });
  await session.send('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] });

  return traffic;
};
