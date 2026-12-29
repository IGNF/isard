/**
 * What the servers of the benchmark add to their files (`scripts/dev/serve.ts`, `bench.ts`): the IGN's Bâtiments 3D through them,
 * its own server answering the pages of a few origins only, and the headers that isolate the pages, so that they can
 * measure the memory of their workers too (`performance.measureUserAgentSpecificMemory`)
 */

/** The Bâtiments 3D's server, as `/proxy/bat3/…` */
const BAT3 = 'https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net';

/** Cross-origin isolated, the other origins' resources loaded without credentials */
export const ISOLATED = {
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Embedder-Policy': 'credentialless',
};

/** The answer of the proxy to a request of `/proxy/bat3/…`, undefined for any other */
export const proxy = async (path: string): Promise<Response | undefined> => {
  if (!path.startsWith('/proxy/bat3/')) return undefined;

  const answer = await fetch(`${BAT3}/${path.slice('/proxy/bat3/'.length)}`);
  const headers = new Headers(answer.headers);

  // Bun's fetch has inflated it already
  headers.delete('content-encoding');
  headers.delete('content-length');

  return new Response(answer.body, { status: answer.status, headers });
};
