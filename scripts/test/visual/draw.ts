/**
 * A case drawn: its page opened in a browser, waited on until the map is done (no request, no worker job and no frame
 * for a while), its map's canvas taken as a PNG. Only the canvas: HTML panels, controls and markers use the system's
 * fonts, which differ from a machine to another.
 */
import { type Browser, type Frame, type Page, test as playwright } from '@playwright/test';
import type { Case } from './cases.ts';
import { clear, type Traffic } from './fixtures.ts';
import { refuseNewerLimits } from './safari-limits.ts';

/** Quiet network this long (and no frame asked for) means the map is done */
const QUIET_MS = 1500;
/** A poll of the page answered later than this: its main thread was busy */
const BUSY_MS = 500;
/** A case not done after this is taken as it is, and said so */
export const TIMEOUT_MS = 90_000;
/** A worker job unanswered this long no longer counts as activity */
const WORKER_JOB_MS = 10_000;
/** How often the page is asked whether it is done */
const POLL_MS = 250;
/** A map not idle this long after the page went quiet: the page polled again */
const IDLE_MS = 5000;

/** What a case drew, and what went wrong on the way */
export interface Drawn {
  /** The map's canvas, PNG */
  shot: Buffer;
  /** Seconds from the page's opening to the picture */
  seconds: number;
  /** Not done before `TIMEOUT_MS`: taken as it was */
  timedOut: boolean;
  /** The page's uncaught errors */
  errors: string[];
  /** Requests to an origin the case may not reach (a closed network) */
  leaked: string[];
  /** What the page's Content Security Policy refused */
  refused: string[];
}

/**
 * Run in the page before its scripts: keeps its maps once made (`__isardMaps`, isard's profiling hook), counts the
 * frames asked for (`__frames`) and those not drawn yet (`__waiting()`), pins the clock of a frozen case, counts the
 * jobs sent to workers until their answer (`__jobs()`), records what the Content Security Policy refused (`__csp`),
 * hides everything but the map's canvas
 */
export const instrument = (frozen: boolean) => `(() => {
  const raf = window.requestAnimationFrame.bind(window);
  window.__csp = [];
  document.addEventListener('securitypolicyviolation', (e) => {
    window.__csp.push(e.effectiveDirective + ' ' + e.blockedURI);
  });
  window.__isardProfile = true;
  window.__frames = 0;
  ${frozen ? 'const t = performance.now(); performance.now = () => t;' : ''}
  // A frame asked for and not drawn yet: on SwiftShader, the browser holds the frames for seconds while the GPU
  // process draws the one before, the page waiting on it with nothing else to show
  const waiting = new Set();
  window.__waiting = () => waiting.size;
  window.requestAnimationFrame = (callback) => {
    window.__frames++;
    const id = raf((now) => {
      waiting.delete(id);
      callback(${frozen ? 't' : 'now'});
    });
    waiting.add(id);
    return id;
  };
  const cancel = window.cancelAnimationFrame.bind(window);
  window.cancelAnimationFrame = (id) => {
    waiting.delete(id);
    cancel(id);
  };
  // A tile decoded in a worker asks for no request nor frame meanwhile, yet the page is not done. A message with an
  // id starts a job, except a cancellation (the decoding tasks' 'cancel', the basemap's 'abort') which ends it and a
  // 'forget' (no answer: what a worker kept let go). A job ends with its last answer: an answer with 'more' is a
  // task's partial result (an IFC file's storeys), its task goes on. Jobs older than WORKER_JOB_MS are dropped, for
  // workers that do not answer each message
  const jobs = new Map();
  const Native = window.Worker;
  window.__jobs = () => {
    const now = Date.now();
    jobs.forEach((at, key) => {
      if (now - at > ${WORKER_JOB_MS}) jobs.delete(key);
    });

    return jobs.size;
  };
  window.Worker = class extends Native {
    constructor(...args) {
      super(...args);
      this.tag = Math.random();
      this.addEventListener('message', (e) => {
        if (e.data?.id !== undefined && !e.data.more) jobs.delete(this.tag + ':' + e.data.id);
      });
    }
    postMessage(message, transfer) {
      const key = this.tag + ':' + message?.id;

      if (message?.id === undefined || message.type === 'forget') return super.postMessage(message, transfer);
      if (message.type === 'cancel' || message.type === 'abort') jobs.delete(key);
      else jobs.set(key, Date.now());

      return super.postMessage(message, transfer);
    }
  };
  // A constructable sheet: a strict Content Security Policy (an example on a closed network) refuses a <style>
  document.addEventListener('DOMContentLoaded', () => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync('body * { visibility: hidden !important; } #map canvas, iframe { visibility: visible !important; }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  });
})();`;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** The requests of `traffic` to an origin `allowed` does not list, nor the tests' own (`origin`) */
const leakedFrom = (traffic: Traffic, origin: string, allowed: readonly string[] | undefined) =>
  allowed
    ? [...traffic.asked].filter((u) => {
        const at = new URL(u);

        return at.origin !== origin && !['data:', 'blob:'].includes(at.protocol) && !allowed.includes(at.origin);
      })
    : [];

/**
 * Whether the maps of `frame`'s page, in any of its frames, are made and idle (`whenIdle`: everything in view loaded
 * and drawn, the camera settled on what it stands on), within IDLE_MS; a frozen case's only made (it asks for a frame
 * every frame, never idle). None made yet: under load, the GPU device and the engine take longer than the quiet time
 */
const mapsIdle = async (frame: Frame, frozen: boolean) => {
  const counts = await Promise.all(
    frame
      .page()
      .frames()
      .map((f) =>
        f.evaluate(
          `(async () => {
            const maps = window.__isardMaps ?? [];
            const idle = ${frozen} || (await Promise.race([
              Promise.all(maps.map((map) => map.whenIdle())).then(() => true),
              new Promise((resolve) => setTimeout(() => resolve(false), ${IDLE_MS})),
            ]));

            return idle ? maps.length : -1e9;
          })()`,
        ),
      )
      // A frame gone meanwhile (a page replacing an iframe) holds no map
      .map((count) => count.catch(() => 0)),
  );
  const made = counts.reduce((sum: number, n) => sum + Number(n), 0);

  return made > 0;
};

/**
 * Waits until the map of `frame` is done: no request for QUIET_MS, no worker job unanswered, no frame asked for during
 * the last second nor one still to be drawn (unless frozen, or its page has a loop of its own), then its maps made and
 * idle (`mapsIdle`). A poll held
 * up by the page's main thread (a long task: thousands of buildings extruded), or a tile still in a worker, is no
 * quiet time: what the page does next (the basemap's label tiles) has not been asked for yet. Gives up TIMEOUT_MS
 * after `start`: the picture is then taken as it is
 */
export const waitUntilDone = async (
  frame: Frame,
  traffic: Traffic,
  { frozen, ownLoop }: Pick<Case, 'frozen' | 'ownLoop'>,
  start: number,
) => {
  let frames: unknown = -1;
  let still = 0;

  while (Date.now() - start < TIMEOUT_MS) {
    await sleep(POLL_MS);

    const askedAt = Date.now();
    const now: unknown = await frame.evaluate('window.__frames');
    const jobs: unknown = await frame.evaluate('window.__jobs()');
    const waiting: unknown = await frame.evaluate('window.__waiting()');
    const busy = Date.now() - askedAt > BUSY_MS || (typeof jobs === 'number' && jobs > 0);

    if (busy) traffic.lastActivity = Date.now();
    still = now === frames && waiting === 0 && !busy ? still + POLL_MS : 0;
    frames = now;
    if (
      traffic.pending === 0 &&
      Date.now() - traffic.lastActivity >= QUIET_MS &&
      (frozen || ownLoop || still >= 1000)
    ) {
      if (await mapsIdle(frame, frozen)) break;
      // Waited on, or not made yet: quiet again from now on (whenIdle drew a frame)
      frames = await frame.evaluate('window.__frames');
      still = 0;
    }
  }
  if (frozen) await sleep(1000);
  // Two more frames, the last one composited
  await frame.evaluate('new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))');
};

/** `test`'s page opened, waited on until its map is done, its canvas taken */
const capture = async (
  page: Page,
  traffic: Traffic,
  origin: string,
  test: Case,
  start: number,
): Promise<{ shot: Buffer; refused: string[] }> => {
  await page.goto(`${origin}${test.path}`, { waitUntil: 'load' });

  const frame = page.mainFrame();

  await frame.waitForSelector('#map canvas', { timeout: TIMEOUT_MS });
  // One step in the report, however many polls it takes
  await playwright.step('wait until the map is done', () => waitUntilDone(frame, traffic, test, start));

  const refused: unknown = await frame.evaluate('window.__csp');
  const shot = await frame.locator('#map canvas').first().screenshot({ type: 'png', animations: 'allow' });

  return { shot, refused: Array.isArray(refused) ? refused.map(String) : [] };
};

/** `test` drawn in a page of its own in `browser`, its requests counted in `traffic`, its page served at `origin` */
export const draw = async (browser: Browser, traffic: Traffic, origin: string, test: Case): Promise<Drawn> => {
  const [width, height] = test.viewport;
  const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  const errors: string[] = [];

  page.on('pageerror', (e) => errors.push(String(e)));
  await page.addInitScript(refuseNewerLimits);
  await page.addInitScript(instrument(test.frozen));
  clear(traffic);

  const start = Date.now();
  // Closed whatever happens: a page left open would go on asking for tiles, counted in the next case's traffic
  const { shot, refused } = await capture(page, traffic, origin, test, start).finally(() => context.close());
  const seconds = (Date.now() - start) / 1000;

  return {
    shot,
    seconds,
    timedOut: seconds * 1000 >= TIMEOUT_MS,
    errors,
    leaked: leakedFrom(traffic, origin, test.allowed),
    refused,
  };
};
