/**
 * What is left to do for the version of the repository: published on npm or not, its GitHub release made or not, with
 * all its files or not. A release that failed half way (npm took the package, GitHub refused the release) is finished
 * by running the Release workflow again on the same commit.
 *
 *   bun scripts/release/release-state.ts     what is left, and `new=true|false` for the workflow (`GITHUB_OUTPUT`)
 */
import { appendFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';
import { type CliPackage, cliPackages } from './cli-packages.ts';

/** What a command of npm or gh gave */
export interface Answer {
  exitCode: number;
  stdout: string;
  stderr: string;
}

/** The field `npm view` printed; undefined when npm says the package or the version is not there (`E404`, or nothing
 * printed). Any other failure (the network, the registry down) throws: not an absence */
export const npmField = ({ exitCode, stdout, stderr }: Answer): string | undefined => {
  if (exitCode === 0) return stdout.trim() || undefined;
  if (/\bE404\b/.test(stderr)) return undefined;

  throw new Error(`npm did not answer (${exitCode}): ${stderr.trim()}`);
};

/** The files of the release `gh release view --json assets` printed; undefined when there is no such release. Any other
 * failure throws */
export const releaseFiles = ({ exitCode, stdout, stderr }: Answer): string[] | undefined => {
  if (exitCode === 0) {
    const { assets }: { assets: { name: string }[] } = JSON.parse(stdout);

    return assets.map(({ name }) => name);
  }
  if (/release not found/.test(stderr)) return undefined;

  throw new Error(`GitHub did not answer (${exitCode}): ${stderr.trim()}`);
};

/** The file of a platform's binary in the GitHub release (`isard-linux-x64`, `isard-win32-x64.exe`) */
export const binaryFile = ({ binary, os, cpu }: CliPackage): string => binary.replace('isard', `isard-${os}-${cpu}`);

/** The files a version's GitHub release carries: its bill of materials, the binaries */
export const expectedFiles = (version: string): string[] => [
  `isard-${version}.cdx.json`,
  ...cliPackages().map(binaryFile),
];

/** What is left of a release: publish it all, finish its GitHub release (the files it lacks; made first when it has
 * none), nothing, or `stuck`: published from another commit without a release, which only that commit's run can make */
export type Remaining =
  | { step: 'publish' }
  | { step: 'finish'; create: boolean; files: string[] }
  | { step: 'stuck'; commit: string }
  | { step: 'nothing' };

/** `published`: the commit npm says the version was published from, undefined when the version is not on npm; `commit`:
 * the one released now; `files`: those of the GitHub release, undefined without one */
export const remaining = (state: {
  version: string;
  commit: string;
  published: string | undefined;
  files: string[] | undefined;
}): Remaining => {
  const { version, commit, published, files } = state;

  if (published === undefined) return { step: 'publish' };
  if (published !== commit) return files ? { step: 'nothing' } : { step: 'stuck', commit: published };

  const missing = expectedFiles(version).filter((file) => !files?.includes(file));

  return files && missing.length === 0 ? { step: 'nothing' } : { step: 'finish', create: !files, files: missing };
};

/** A command run for its answer, a failure among them */
const answerOf = async (command: ReturnType<typeof $>): Promise<Answer> => {
  const { exitCode, stdout, stderr } = await command.nothrow().quiet();

  return { exitCode, stdout: stdout.toString(), stderr: stderr.toString() };
};

/** A field of a package on npm (`isard@2.38.1`, `version`), undefined when it is not there */
export const npmView = async (spec: string, field: string): Promise<string | undefined> =>
  npmField(await answerOf($`npm view ${spec} ${field}`));

/** What is left for `name` at `version`, asked of npm and of GitHub */
export const remainingFor = async (name: string, version: string, commit: string): Promise<Remaining> => {
  const onNpm = await npmView(`${name}@${version}`, 'version');

  return remaining({
    version,
    commit,
    published: onNpm && ((await npmView(`${name}@${version}`, 'gitHead')) ?? 'an unknown commit'),
    files: releaseFiles(await answerOf($`gh release view v${version} --json assets`)),
  });
};

/** Said when a version is on npm without its GitHub release, and cannot be finished from here */
export const stuckMessage = (version: string, commit: string): string =>
  `isard@${version} is on npm without its GitHub release: run the Release workflow of ${commit} again, which finishes it`;

if (import.meta.main) {
  const manifest: { name: string; version: string } = JSON.parse(
    readFileSync(join(import.meta.dir, '../../packages/typescript/package.json'), 'utf8'),
  );
  const { name, version } = manifest;
  const commit = process.env.RELEASE_SHA ?? (await $`git rev-parse HEAD`.text()).trim();
  const known = (await npmView(name, 'name')) !== undefined;
  const left = known ? await remainingFor(name, version, commit) : undefined;

  if (!left) {
    // Not on npm at all: its first version is published by hand (trusted publishing is set up after it)
    console.log(
      `::notice::${name} is not on npm yet: publish its first version by hand, then add this workflow as its trusted publisher`,
    );
  } else console.log(`${name} ${version}: ${left.step}`);
  if (left?.step === 'stuck') {
    console.log(`::error::${stuckMessage(version, left.commit)}`);
    process.exit(1);
  }
  if (process.env.GITHUB_OUTPUT) {
    appendFileSync(process.env.GITHUB_OUTPUT, `new=${left?.step === 'publish' || left?.step === 'finish'}\n`);
  }
}
