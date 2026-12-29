/**
 * The native app (`apps/native`, `isard-native`) as a Mac application: `target/dist/isard.app`, a universal binary
 * (Apple Silicon and Intel joined by `lipo`), its `Info.plist` (the workspace's version) and its icon made from
 * `docs/public/logo.svg`, signed ad hoc; then `target/dist/isard-<version>.dmg`, the app beside a link to
 * /Applications. Run by hand on a Mac (`lipo`, `codesign`, `sips`, `iconutil`, `hdiutil` are Apple's), when a dmg is
 * wanted: after a release, `--upload` attaches it to the version's GitHub release (not built by the CI: a macOS runner
 * for every release, for an app made on demand).
 *
 * Not signed with a Developer ID nor notarized yet (#540: an Apple Developer account first): the ad-hoc signature only
 * lets the binary run (lipo drops the linker's own, and an unsigned arm64 binary is killed on Apple Silicon), and
 * Gatekeeper asks once before opening the app (right-click → Open; see apps/native/README.md).
 *
 *   bun run app:macos               both architectures, the rustup targets added when missing
 *   bun run app:macos --host-only   this Mac's architecture alone (no cross build, no lipo): quicker, not universal
 *   bun run app:macos --upload      then attached to the GitHub release of its version (`gh`, the release made first);
 *                                   refused unless the checkout is the release's commit, without a change
 *
 * Reading the output: `── <step>` before each step and its tools' output (Cargo's, hdiutil's), then what was made:
 * the app and the dmg with their sizes, the binary's architectures, and how to open them.
 */
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { join, relative } from 'node:path';
import { $ } from 'bun';
import { readArgs } from '../shared/args';
import { megabytes } from '../shared/stats';

/** The rustup targets of a universal binary */
const TARGETS = ['aarch64-apple-darwin', 'x86_64-apple-darwin'] as const;

/**
 * The lowest macOS the app runs on, the binary's deployment target and the plist's `LSMinimumSystemVersion`: 11.0 is
 * the first macOS on Apple Silicon (the arm64 slice cannot go lower) and runs on Macs that all have Metal, which wgpu
 * draws with; the Intel slice is held to it too, so both slices and the plist say the same
 */
export const MINIMUM_MACOS = '11.0';

/** The binary, as the crate names it */
const BINARY = 'isard-native';

/** The workspace's version (`[workspace.package]` of the root Cargo.toml), every crate's */
export const workspaceVersion = (cargoToml: string): string | undefined => {
  const section = cargoToml.split(/^\[workspace\.package\]$/m)[1]?.split(/^\[/m)[0];

  return section?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
};

/** The bundle's Info.plist: its name, identifier, version, executable, icon and minimum macOS */
export const infoPlist = (version: string): string => {
  const entries: [string, string][] = [
    ['CFBundleName', '<string>isard</string>'],
    ['CFBundleDisplayName', '<string>isard</string>'],
    ['CFBundleIdentifier', '<string>fr.ign.isard</string>'],
    ['CFBundleExecutable', `<string>${BINARY}</string>`],
    ['CFBundlePackageType', '<string>APPL</string>'],
    ['CFBundleInfoDictionaryVersion', '<string>6.0</string>'],
    ['CFBundleShortVersionString', `<string>${version}</string>`],
    ['CFBundleVersion', `<string>${version}</string>`],
    ['CFBundleIconFile', '<string>isard</string>'],
    ['LSMinimumSystemVersion', `<string>${MINIMUM_MACOS}</string>`],
    ['LSApplicationCategoryType', '<string>public.app-category.reference</string>'],
    ['NSHighResolutionCapable', '<true/>'],
    [
      'NSHumanReadableCopyright',
      "<string>© 2026 Institut National de l'Information Géographique et Forestière, MIT License</string>",
    ],
  ];

  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">',
    '<plist version="1.0">',
    '<dict>',
    ...entries.map(([key, value]) => `  <key>${key}</key>\n  ${value}`),
    '</dict>',
    '</plist>',
    '',
  ].join('\n');
};

/** The sizes of a macOS iconset: each one at 1× and 2× (Apple's Human Interface Guidelines, app icons) */
const ICON_SIZES = [16, 32, 128, 256, 512];

/**
 * The logo framed as a macOS app icon: Apple's grid keeps the icon's shape at 824 of 1024 pixels, centred, the rest
 * transparent (an icon filling its square looks bigger than the others in the Dock). The logo's 64 units widened to
 * 64 × 1024 / 824 by its viewBox
 */
const framedLogo = (svg: string): string => {
  const side = (64 * 1024) / 824;
  const margin = (side - 64) / 2;

  return svg.replace('viewBox="0 0 64 64"', `viewBox="${-margin} ${-margin} ${side} ${side}"`);
};

/**
 * Why the app of this checkout must not go to the release `tag`, undefined when it may: the version in Cargo.toml stays
 * the same until the next release, so only the tag's own commit (`tagged`), unchanged (`status`: `git status
 * --porcelain`), builds what was released
 */
export const uploadRefusal = (tag: string, tagged: string, head: string, status: string): string | undefined => {
  if (head !== tagged) {
    return `--upload: the checkout is at ${head.slice(0, 10)}, the release ${tag} at ${tagged.slice(0, 10)}: git checkout ${tag} first`;
  }

  return status.trim()
    ? `--upload: the checkout has changes the release ${tag} does not:\n${status.trimEnd()}`
    : undefined;
};

/** A folder's size on disk, its files summed */
const folderSize = (path: string): number =>
  readdirSync(path, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => statSync(join(entry.parentPath, entry.name)).size)
    .reduce((a, b) => a + b, 0);

const step = (what: string) => console.log(`\n── ${what}`);

const fail = (message: string): never => {
  console.error(message);
  process.exit(1);
};

const main = async () => {
  if (process.platform !== 'darwin') {
    fail('A Mac application is made on macOS: lipo, codesign, iconutil and hdiutil are Apple tools');
  }

  const root = join(import.meta.dir, '../..');
  $.cwd(root);

  const args = readArgs();
  const hostOnly = args.has('host-only');
  const upload = args.has('upload');
  const version =
    workspaceVersion(readFileSync(join(root, 'Cargo.toml'), 'utf8')) ??
    fail('No [workspace.package] version in Cargo.toml');
  const hostTarget = process.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin';
  const targets = hostOnly ? [hostTarget] : [...TARGETS];

  const tag = `v${version}`;

  if (upload) {
    // Checked before the build, minutes long. The release is the Release workflow's (.github/workflows/release.yml): a
    // dmg goes to an existing one only
    if ((await $`gh release view ${tag}`.quiet().nothrow()).exitCode !== 0) {
      fail(`No GitHub release ${tag}: release the version first, then upload its dmg`);
    }

    // The tag as GitHub has it: a release made there leaves no tag in this clone until it is fetched
    const tagged = (await $`gh api ${`repos/{owner}/{repo}/commits/${tag}`} --jq .sha`.text()).trim();
    const head = (await $`git rev-parse HEAD`.text()).trim();
    const refusal = uploadRefusal(tag, tagged, head, await $`git status --porcelain`.text());

    if (refusal) fail(refusal);
  }

  const dist = join(root, 'target/dist');
  const app = join(dist, 'isard.app');
  const contents = join(app, 'Contents');
  const work = join(dist, 'work');

  rmSync(app, { recursive: true, force: true });
  rmSync(work, { recursive: true, force: true });
  mkdirSync(join(contents, 'MacOS'), { recursive: true });
  mkdirSync(join(contents, 'Resources'), { recursive: true });
  mkdirSync(work, { recursive: true });

  step(`the binary, release, for ${targets.join(' and ')} (macOS ${MINIMUM_MACOS} and later)`);
  const installed = (await $`rustup target list --installed`.text()).split('\n');
  const missing = targets.filter((target) => !installed.includes(target));

  if (missing.length) {
    await $`rustup target add ${missing}`;
  }
  await $`cargo build --release -p isard-native ${targets.flatMap((target) => ['--target', target])}`.env({
    ...process.env,
    MACOSX_DEPLOYMENT_TARGET: MINIMUM_MACOS,
  });

  const binaries = targets.map((target) => join(root, 'target', target, 'release', BINARY));
  const executable = join(contents, 'MacOS', BINARY);
  // One slice or both joined; lipo also copies a single one
  await $`lipo -create ${binaries} -output ${executable}`;
  const architectures = (await $`lipo -archs ${executable}`.text()).trim();

  step('Info.plist');
  writeFileSync(join(contents, 'Info.plist'), infoPlist(version));
  await $`plutil -lint ${join(contents, 'Info.plist')}`;

  step('the icon, from docs/public/logo.svg');
  writeFileSync(join(work, 'icon.svg'), framedLogo(readFileSync(join(root, 'docs/public/logo.svg'), 'utf8')));
  // Quick Look draws the SVG (WebKit's renderer, its gradients and clips, transparency kept): sips reads no SVG
  await $`qlmanage -t -s 1024 -o ${work} ${join(work, 'icon.svg')}`.quiet();
  const master = join(work, 'icon.svg.png');

  if (!existsSync(master)) {
    fail('Quick Look drew no image of the logo (qlmanage -t)');
  }

  const iconset = join(work, 'isard.iconset');
  mkdirSync(iconset);
  await Promise.all(
    ICON_SIZES.flatMap((size) => [
      $`sips -z ${size} ${size} ${master} --out ${join(iconset, `icon_${size}x${size}.png`)}`.quiet(),
      $`sips -z ${size * 2} ${size * 2} ${master} --out ${join(iconset, `icon_${size}x${size}@2x.png`)}`.quiet(),
    ]),
  );
  await $`iconutil -c icns ${iconset} -o ${join(contents, 'Resources/isard.icns')}`;

  step('signed ad hoc (not a Developer ID: #540)');
  await $`codesign --force --deep --sign - ${app}`;
  await $`codesign --verify --strict ${app}`;

  step('the disk image');
  const staging = join(work, 'dmg');
  const dmg = join(dist, `isard-${version}.dmg`);
  mkdirSync(staging);
  // ditto keeps the bundle's signature and attributes as they are
  await $`ditto ${app} ${join(staging, 'isard.app')}`;
  symlinkSync('/Applications', join(staging, 'Applications'));
  await $`hdiutil create -volname ${`isard ${version}`} -srcfolder ${staging} -ov -format UDZO ${dmg}`;
  rmSync(work, { recursive: true, force: true });

  const appPath = relative(root, app);
  const dmgPath = relative(root, dmg);
  const width = Math.max(appPath.length, dmgPath.length);

  console.log(`
isard ${version} for macOS ${MINIMUM_MACOS} and later (${architectures}${hostOnly ? ', this Mac only: --host-only' : ''})

  ${appPath.padEnd(width)}   ${megabytes(folderSize(app))}
  ${dmgPath.padEnd(width)}   ${megabytes(statSync(dmg).size)}

  open ${appPath.padEnd(width)}   runs it from here
  open ${dmgPath.padEnd(width)}   mounts it: drag isard into Applications

Not notarized: a copy downloaded is opened once with right-click → Open (or System Settings → Privacy & Security →
Open Anyway), or after xattr -dr com.apple.quarantine /Applications/isard.app.`);

  if (upload) {
    await $`gh release upload ${tag} ${dmg} --clobber`;
    console.log(`\n${dmgPath} attached to the GitHub release ${tag}`);
  }
};

if (import.meta.main) {
  await main();
}
