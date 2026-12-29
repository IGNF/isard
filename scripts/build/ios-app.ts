/**
 * The native app (`apps/native`, `isard-native`) on iOS, drawn on Metal without wgpu (#528: its Metal backend, the
 * only one there): `target/dist/ios/isard.app`, the binary built for the iOS simulator (`aarch64-apple-ios-sim`), its
 * `Info.plist` (the workspace's version), installed on the booted simulator and launched, its output in this terminal.
 * Run by hand on a Mac with Xcode (`xcrun simctl`); a simulator booted first if none is.
 *
 * A phone needs the app signed with an Apple Developer account's provisioning profile (#540): not done yet, the
 * simulator only.
 *
 *   bun run native:ios                  built, installed and launched on the booted simulator (one booted if none)
 *   bun run native:ios --device=NAME    on the simulator of this name (`xcrun simctl list devices`)
 *   bun run native:ios --no-launch      built and installed, not launched
 *
 * Reading the output: `── <step>` before each step and its tools' output (Cargo's, simctl's), then the app's own
 * output once launched (its errors among it), until it quits or Ctrl-C.
 */
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { $ } from 'bun';
import { readArgs } from '../shared/args';
import { workspaceVersion } from './macos-app.ts';

/** The rustup target of the iOS simulator on Apple Silicon */
const TARGET = 'aarch64-apple-ios-sim';

/** The lowest iOS the app runs on: every iPhone it runs on has Metal 3 */
export const MINIMUM_IOS = '17.0';

/** The binary, as the crate names it, and the app's identifier */
const BINARY = 'isard-native';
export const IDENTIFIER = 'fr.ign.isard.native';

/** The scene delegate's class, as `apps/native/src/app/scene.rs` registers it */
export const SCENE_DELEGATE = 'IsardSceneDelegate';

/** The bundle's Info.plist: its name, identifier, version, executable, minimum iOS, full screen on every iPhone */
export const iosPlist = (version: string): string => {
  const entries: [string, string][] = [
    ['CFBundleName', '<string>isard</string>'],
    ['CFBundleDisplayName', '<string>isard</string>'],
    ['CFBundleIdentifier', `<string>${IDENTIFIER}</string>`],
    ['CFBundleExecutable', `<string>${BINARY}</string>`],
    ['CFBundlePackageType', '<string>APPL</string>'],
    ['CFBundleInfoDictionaryVersion', '<string>6.0</string>'],
    ['CFBundleShortVersionString', `<string>${version}</string>`],
    ['CFBundleVersion', `<string>${version}</string>`],
    ['CFBundleSupportedPlatforms', '<array><string>iPhoneSimulator</string></array>'],
    ['MinimumOSVersion', `<string>${MINIMUM_IOS}</string>`],
    ['LSRequiresIPhoneOS', '<true/>'],
    ['UIDeviceFamily', '<array><integer>1</integer><integer>2</integer></array>'],
    // A launch screen (even empty): the app full screen, not the letterboxed size of the first iPhones
    ['UILaunchScreen', '<dict/>'],
    ['UIRequiresFullScreen', '<true/>'],
    ['UIStatusBarHidden', '<true/>'],
    // The status bar hidden by the plist, not by a view controller the app does not have
    ['UIViewControllerBasedStatusBarAppearance', '<false/>'],
    // The scene lifecycle, which iOS 27 requires: one scene, its delegate the app's (`apps/native/src/app/scene.rs`),
    // which gives it winit's window
    [
      'UIApplicationSceneManifest',
      [
        '<dict>',
        '    <key>UIApplicationSupportsMultipleScenes</key>',
        '    <false/>',
        '    <key>UISceneConfigurations</key>',
        '    <dict>',
        '      <key>UIWindowSceneSessionRoleApplication</key>',
        '      <array>',
        '        <dict>',
        '          <key>UISceneConfigurationName</key>',
        '          <string>Default</string>',
        '          <key>UISceneDelegateClassName</key>',
        `          <string>${SCENE_DELEGATE}</string>`,
        '        </dict>',
        '      </array>',
        '    </dict>',
        '  </dict>',
      ].join('\n'),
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

/** A simulator as `simctl` lists it */
export interface Simulator {
  udid: string;
  name: string;
  state: string;
}

/** The simulator to run on: `name`'s when one is asked for (never another), else the one booted, else the first iPhone */
export const chosenSimulator = (devices: Simulator[], name: string | undefined): Simulator | undefined =>
  name
    ? devices.find((d) => d.name === name)
    : (devices.find((d) => d.state === 'Booted') ?? devices.find((d) => d.name.startsWith('iPhone')));

/** The simulator to run on (`chosenSimulator`), booted */
const simulator = async (name: string | undefined): Promise<string> => {
  const listed = JSON.parse(await $`xcrun simctl list devices available --json`.text()) as {
    devices: Record<string, Simulator[]>;
  };
  const chosen =
    chosenSimulator(Object.values(listed.devices).flat(), name) ??
    fail(name ? `No simulator named ${name} (xcrun simctl list devices)` : 'No iPhone simulator: install one in Xcode');

  if (chosen.state !== 'Booted') {
    step(`the simulator ${chosen.name} booted`);
    await $`xcrun simctl boot ${chosen.udid}`;
  }
  await $`open -a Simulator`.quiet().nothrow();

  return chosen.udid;
};

const step = (what: string) => console.log(`\n── ${what}`);

const fail = (message: string): never => {
  console.error(message);
  process.exit(1);
};

const main = async () => {
  if (process.platform !== 'darwin') {
    fail('An iOS app is built and run on macOS: Xcode and its simulators are Apple tools');
  }

  const root = join(import.meta.dir, '../..');
  $.cwd(root);

  const args = readArgs();
  const version =
    workspaceVersion(readFileSync(join(root, 'Cargo.toml'), 'utf8')) ??
    fail('No [workspace.package] version in Cargo.toml');
  const app = join(root, 'target/dist/ios/isard.app');

  step(`the binary, release, for the iOS simulator (${TARGET}, iOS ${MINIMUM_IOS} and later)`);
  const installed = (await $`rustup target list --installed`.text()).split('\n');

  if (!installed.includes(TARGET)) {
    await $`rustup target add ${TARGET}`;
  }
  await $`cargo build --release -p isard-native --target ${TARGET}`.env({
    ...process.env,
    IPHONEOS_DEPLOYMENT_TARGET: MINIMUM_IOS,
  });

  step('the app: its binary and Info.plist, signed ad hoc');
  rmSync(app, { recursive: true, force: true });
  mkdirSync(app, { recursive: true });
  await $`cp ${join(root, 'target', TARGET, 'release', BINARY)} ${join(app, BINARY)}`;
  writeFileSync(join(app, 'Info.plist'), iosPlist(version));
  await $`plutil -lint ${join(app, 'Info.plist')}`;
  await $`codesign --force --sign - ${app}`;

  const udid = await simulator(args.option('device'));

  step(`installed on the simulator (${relative(root, app)})`);
  await $`xcrun simctl install ${udid} ${app}`;

  if (args.has('no-launch')) {
    return;
  }

  step('launched: its output below, Ctrl-C to stop');
  await $`xcrun simctl launch --console-pty --terminate-running-process ${udid} ${IDENTIFIER}`.nothrow();
};

if (import.meta.main) {
  await main();
}
