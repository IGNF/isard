/** The iOS application's bundle: the Info.plist written */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { IDENTIFIER, iosPlist, MINIMUM_IOS, SCENE_DELEGATE } from './ios-app.ts';

describe('ios app', () => {
  test('writes the version, the executable, the minimum iOS and a launch screen in the plist', () => {
    const plist = iosPlist('2.37.0');

    expect(plist).toContain('<key>CFBundleShortVersionString</key>\n  <string>2.37.0</string>');
    expect(plist).toContain('<key>CFBundleExecutable</key>\n  <string>isard-native</string>');
    expect(plist).toContain(`<key>MinimumOSVersion</key>\n  <string>${MINIMUM_IOS}</string>`);
    expect(plist).toContain(`<key>CFBundleIdentifier</key>\n  <string>${IDENTIFIER}</string>`);
    expect(plist).toContain('<key>UILaunchScreen</key>\n  <dict/>');
  });

  test('declares one scene, its delegate the class the app registers (iOS 27 stops an app without one)', () => {
    const plist = iosPlist('2.37.0');
    const scene = readFileSync(join(import.meta.dir, '../../apps/native/src/app/scene.rs'), 'utf8');

    expect(plist).toContain('<key>UIApplicationSceneManifest</key>');
    expect(plist).toContain(`<key>UISceneDelegateClassName</key>\n          <string>${SCENE_DELEGATE}</string>`);
    expect(scene).toContain(`c"${SCENE_DELEGATE}"`);
  });
});
