/**
 * Where the `isard` command finds its binary: the Rust tool (apps/tools) is built for each platform and published as
 * its own npm package, `isard-cli-<os>-<cpu>` named after Node's `process.platform` and `process.arch`, which `isard`
 * lists as optional dependencies so that npm installs only the one of the machine (each one's `os`, `cpu` and `libc`
 * fields). The packages are made by `scripts/release/cli-packages.ts`.
 */

/** The npm package holding the binary for a platform, `isard-cli-darwin-arm64` */
export const binaryPackage = (platform, arch) => `isard-cli-${platform}-${arch}`;

/**
 * The binary's path to resolve for a platform, `isard-cli-linux-x64/isard`, or undefined when the package `isard`
 * (its optional dependencies, `published`) has none for it. Linux with musl has none: the binaries are built against
 * glibc.
 */
export const binaryPath = ({ platform, arch, musl }, published) => {
  const name = binaryPackage(platform, arch);

  if (musl || !published.includes(name)) return undefined;

  return `${name}/${platform === 'win32' ? 'isard.exe' : 'isard'}`;
};
