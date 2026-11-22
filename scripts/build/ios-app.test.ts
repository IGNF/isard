/** The iOS application's bundle: the Info.plist written */
import { describe, expect, test } from 'bun:test';
import { IDENTIFIER, iosPlist, MINIMUM_IOS } from './ios-app.ts';

describe('ios app', () => {
  test('writes the version, the executable, the minimum iOS and a launch screen in the plist', () => {
    const plist = iosPlist('2.37.0');

    expect(plist).toContain('<key>CFBundleShortVersionString</key>\n  <string>2.37.0</string>');
    expect(plist).toContain('<key>CFBundleExecutable</key>\n  <string>isard-native</string>');
    expect(plist).toContain(`<key>MinimumOSVersion</key>\n  <string>${MINIMUM_IOS}</string>`);
    expect(plist).toContain(`<key>CFBundleIdentifier</key>\n  <string>${IDENTIFIER}</string>`);
    expect(plist).toContain('<key>UILaunchScreen</key>\n  <dict/>');
  });
});
