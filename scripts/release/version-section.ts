/**
 * The changelog with what `[Unreleased]` holds made the section of `version`, `date` its day. A changelog that has the
 * section already is given back as it is: a preparation run again after a step failed must not add a second one, the
 * GitHub release would take its notes from it.
 */
export const withVersionSection = (changelog: string, version: string, date: string): string => {
  if (changelog.includes(`\n## [${version}]`)) return changelog;

  const unreleased = /^## \[Unreleased\]\n/m;

  if (!unreleased.test(changelog)) throw new Error('CHANGELOG.md: no "## [Unreleased]" section');

  return changelog.replace(
    unreleased,
    () => `## [Unreleased]\n\n## [${version}] - ${date}\n\nWith \`isard-map\` (Python) ${version}.\n`,
  );
};
