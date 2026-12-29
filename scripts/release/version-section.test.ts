/** The changelog as `release:prepare` leaves it: the unreleased changes under the version, once */
import { describe, expect, test } from 'bun:test';
import { withVersionSection } from './version-section.ts';

const CHANGELOG =
  '# Changelog\n\n## [Unreleased]\n\n### Added\n\n- A.\n\n## [2.0.0] - 2026-10-30\n\n### Fixed\n\n- F.\n';
const PREPARED =
  '# Changelog\n\n## [Unreleased]\n\n## [2.1.0] - 2026-11-05\n\nWith `isard-map` (Python) 2.1.0.\n\n### Added\n\n- A.\n\n## [2.0.0] - 2026-10-30\n\n### Fixed\n\n- F.\n';

describe('the changelog of a release', () => {
  test("the unreleased changes become the version's section", () => {
    expect(withVersionSection(CHANGELOG, '2.1.0', '2026-11-05')).toBe(PREPARED);
  });

  test('prepared twice for one version, it keeps a single section', () => {
    expect(withVersionSection(PREPARED, '2.1.0', '2026-11-06')).toBe(PREPARED);
  });

  test('a changelog without an [Unreleased] section is refused', () => {
    expect(() => withVersionSection('# Changelog\n', '2.1.0', '2026-11-05')).toThrow('Unreleased');
  });
});
