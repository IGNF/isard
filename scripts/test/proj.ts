/** The PROJ installed, whose tools the fixtures are made with: its release, for their provenance */
export const projRelease = (): string => {
  // `proj` without arguments says its release, then its usage, on the error output
  const said = new TextDecoder().decode(Bun.spawnSync(['proj']).stderr);
  const release = /Rel\. ([\d.]+)/.exec(said)?.[1];

  if (!release) throw new Error(`proj: no release in what it says: ${said.slice(0, 80)}`);

  return `PROJ ${release}`;
};
