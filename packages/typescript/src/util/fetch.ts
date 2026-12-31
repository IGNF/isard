/** Requests that fail as one: an error saying which URL answered which status */

import { isRecord } from './guards.ts';
import { requestInit } from './requests.ts';

/** A request's failure: `isard: <url>: HTTP <status>` */
export const httpError = (url: string | URL, status: number): Error =>
  new Error(`isard: ${String(url)}: HTTP ${status}`);

/** The words a module's error says when to ask again with (`isard_system::web::failures`) */
const ASK_AGAIN = ['never', 'refused', 'slower', 'later'] as const;

/** When what failed is worth asking again (`isard_system::retry::AskAgain`): never when the same request would get the
 * same answer (a file that cannot be read); refused when the server refuses the credentials (401, 403), which the page
 * may renew; slower when the server asks for fewer requests */
export type AskAgain = (typeof ASK_AGAIN)[number];

/** What a module's error says of asking again (its `askAgain`); undefined for another error */
export const askAgainOf = (error: unknown): AskAgain | undefined => {
  const again = error instanceof Error && isRecord(error) ? error.askAgain : undefined;

  return ASK_AGAIN.find((word) => word === again);
};

/** An error that says when to ask again (nothing for undefined) */
export const errorAskingAgain = (message: string, askAgain: AskAgain | undefined): Error =>
  Object.assign(new Error(message), askAgain && { askAgain });

/** Milliseconds a server may take to answer; its body then comes as slowly as it must. The native client's limit
 * (`isard_system::ports::fetch::SILENCE`), written here as no module is loaded yet for the first requests */
export const ANSWER_TIMEOUT_MS = 30_000;

/** A request with the page's rules (`requestInit`: its headers, refused outside the allowed origins: a rejection).
 * Rejected with a `TimeoutError` when no answer began within `ANSWER_TIMEOUT_MS` */
export const request = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  const given = requestInit(url, init);
  const late = new AbortController();
  const timer = setTimeout(() => {
    late.abort(new DOMException(`isard: ${String(url)}: no answer in ${ANSWER_TIMEOUT_MS / 1000} s`, 'TimeoutError'));
  }, ANSWER_TIMEOUT_MS);

  try {
    return await fetch(url, {
      ...given,
      signal: given.signal ? AbortSignal.any([given.signal, late.signal]) : late.signal,
    });
  } finally {
    clearTimeout(timer);
  }
};

/** A request with the page's rules whose response is ok, else an `httpError` */
export const fetchOk = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  const response = await request(url, init);

  if (!response.ok) throw httpError(url, response.status);

  return response;
};

/** Whether a status may be another one a moment later: a request the server gave up waiting for, too many requests, the
 * server's own failure (`isard_system::retry::may_pass`) */
export const mayPass = (status: number): boolean => status === 408 || status === 429 || status >= 500;
