/**
 * Invites a colleague to the mobile app (docs › On a phone): the `Mobile access` workflow runs it on an issue opened
 * with the access form. The email given is invited to the Expo organization that owns the app (`app.json`'s `owner`),
 * as a viewer: Expo Go opens a project's updates for its organization's members only. Then the issue is answered, its
 * email masked, and closed. Who can open an issue on the repository is who can ask.
 *
 *   EXPO_TOKEN (an Expo access token of an admin of the organization), ISSUE (the issue's number), GH_TOKEN
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';

const API = 'https://api.expo.dev/graphql';
const issue = process.env.ISSUE ?? '';
const token = process.env.EXPO_TOKEN ?? '';
const repo = process.env.GITHUB_REPOSITORY ?? 'IGNF/isard';
const owner: unknown = JSON.parse(readFileSync(join(import.meta.dir, '../apps/mobile/app.json'), 'utf8')).expo?.owner;

/** The issue answered (and closed when done) */
const answer = async (text: string, done: boolean) => {
  await $`gh issue comment ${issue} --repo ${repo} --body ${text}`;
  if (done) await $`gh issue close ${issue} --repo ${repo}`;
};

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

/** A query to Expo's API: its data, or its first error thrown */
const expo = async (query: string, variables: Record<string, unknown>): Promise<Record<string, unknown>> => {
  const response = await fetch(API, {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
    body: JSON.stringify({ query, variables }),
  });
  const reply: unknown = await response.json().catch(() => undefined);
  const [error] = isRecord(reply) && Array.isArray(reply.errors) ? reply.errors : [];

  if (error !== undefined) throw new Error(isRecord(error) ? String(error.message) : String(error));
  if (!isRecord(reply) || !isRecord(reply.data)) throw new Error(`Expo's API answered ${response.status}`);

  return reply.data;
};

const body = (await $`gh issue view ${issue} --repo ${repo} --json body --jq .body`.text()).trim();

// The form's field: its heading, then the value
const given = /^### Your email\s+(\S+@\S+\.\S+)\s*$/m.exec(body)?.[1];
const email = given?.toLowerCase();

if (!given || !email) {
  await answer('No email found in the form: open a new request with the email of your Expo account.', true);
  process.exit(0);
}
if (!token || typeof owner !== 'string') {
  await answer('The invitations are not set up yet (no Expo token): the maintainer will invite you.', false);
  process.exit(0);
}

try {
  const { account } = await expo('query ($name: String!) { account { byName(accountName: $name) { id } } }', {
    name: owner,
  });
  const id = isRecord(account) && isRecord(account.byName) ? account.byName.id : undefined;

  if (typeof id !== 'string') throw new Error(`no Expo account ${owner}`);
  await expo(
    'mutation ($account: ID!, $email: String!) { userInvitation { createUserInvitationForAccount(accountID: $account, email: $email, permissions: [VIEW]) { id } } }',
    { account: id, email },
  );
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);

  await answer(`The invitation failed (${message}): the maintainer will look at it.`, false);
  process.exit(1);
}

// The email out of the issue once used
await $`gh issue edit ${issue} --repo ${repo} --body ${body.replace(given, '(sent)')}`;
await answer(
  `Invited to the Expo organization **${owner}**: accept the invitation in the email Expo sent (create your account then, if needed), sign in to Expo Go, scan the code of the documentation's *On a phone* page.`,
  true,
);
