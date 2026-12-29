import { $ } from 'bun';

/** A crate compiled into what ships, its license as its Cargo.toml writes it */
export interface ShippedCrate {
  name: string;
  version: string;
  license?: string;
}

/**
 * The crates `crate` is compiled from for `target`, itself included (`cargo tree`, run in the repository at `root`).
 * The procedural macros are left out with all they depend on (`syn`, `quote`…): they run in the compiler and are not
 * in what ships.
 */
export const shippedCrates = async (root: string, crate: string, target: string): Promise<ShippedCrate[]> => {
  const edges = 'normal,no-proc-macro';
  const tree = await $`cargo tree -p ${crate} --target ${target} -e ${edges} --prefix none --format ${'{p}|{l}'}`
    .cwd(root)
    .text();

  // A line: `name vX.Y.Z[ (path)| (*)]|license`
  return tree.split('\n').flatMap((line) => {
    const [spec = '', license = ''] = line.split('|');
    const [, name, version] = /^(\S+) v(\S+)/.exec(spec) ?? [];

    if (!name || !version) return [];

    return [{ name, version, ...(license.trim() ? { license: license.trim() } : {}) }];
  });
};
