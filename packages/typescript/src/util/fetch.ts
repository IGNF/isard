/** Requests that fail as one: an error saying which URL answered which status */

import { isRecord } from './guards.ts';
import { requestInit } from './requests.ts';

/** A request's failure: `isard: <url>: HTTP <status>` */
export const httpError = (url: string | URL, status: number): Error =>
  new Error(`isard: ${String(url)}: HTTP ${status}`);

/** When what failed is worth asking again (`isard_system::retry::AskAgain`): never for a refusal or a file that cannot
 * be read, the same request getting the same answer; slower when the server asks for fewer requests */
export type AskAgain = 'never' | 'slower' | 'later';

/** What a module's error says of asking again (its `askAgain`); undefined for another error */
export const askAgainOf = (error: unknown): AskAgain | undefined => {
  const again = error instanceof Error && isRecord(error) ? error.askAgain : undefined;

  return again === 'never' || again === 'slower' || again === 'later' ? again : undefined;
};

/** An error that says when to ask again (nothing for undefined) */
export const errorAskingAgain = (message: string, askAgain: AskAgain | undefined): Error =>
  Object.assign(new Error(message), askAgain && { askAgain });

/** A request with the page's rules (`requestInit`: its headers, refused outside the allowed origins: a rejection) */
export const request = async (url: string | URL, init?: RequestInit): Promise<Response> =>
  fetch(url, requestInit(url, init));

/** A request with the page's rules whose response is ok, else an `httpError` */
export const fetchOk = async (url: string | URL, init?: RequestInit): Promise<Response> => {
  const response = await request(url, init);

  if (!response.ok) throw httpError(url, response.status);

  return response;
};

/** Whether a status may be another one a moment later: a request the server gave up waiting for, too many requests, the
 * server's own failure (`isard_system::retry::may_pass`) */
export const mayPass = (status: number): boolean => status === 408 || status === 429 || status >= 500;
