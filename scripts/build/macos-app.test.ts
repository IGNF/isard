/** The Mac application's bundle: the workspace's version read, the Info.plist written */
import { describe, expect, test } from 'bun:test';
import { infoPlist, MINIMUM_MACOS, workspaceVersion } from './macos-app.ts';

describe('macos app', () => {
  test("reads the workspace's version, not a dependency's", () => {
    const cargo =
      '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "2.37.0"\n\n[workspace.dependencies]\nglam = { version = "0.30" }\n';

    expect(workspaceVersion(cargo)).toBe('2.37.0');
    expect(workspaceVersion('[workspace.dependencies]\nversion = "1.0.0"\n')).toBeUndefined();
  });

  test('writes the version, the executable and the minimum macOS in the plist', () => {
    const plist = infoPlist('2.37.0');

    expect(plist).toContain('<key>CFBundleShortVersionString</key>\n  <string>2.37.0</string>');
    expect(plist).toContain('<key>CFBundleExecutable</key>\n  <string>isard-native</string>');
    expect(plist).toContain(`<key>LSMinimumSystemVersion</key>\n  <string>${MINIMUM_MACOS}</string>`);
    expect(plist).toContain('<key>CFBundleIdentifier</key>\n  <string>fr.ign.isard</string>');
  });
});
