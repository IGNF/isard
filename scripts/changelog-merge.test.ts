/** CHANGELOG.md's merge driver: branches' entries added in their sections, rewrites followed, the rest left to git */
import { describe, expect, test } from 'bun:test';
import { entries, merge } from './changelog-merge.ts';

const file = (unreleased: string, released = '- An old fix.') =>
  `# Changelog\n\n## [Unreleased]\n\n${unreleased}\n\n## [1.0.0] - 2026-11-01\n\n### Fixed\n\n${released}\n`;

const base = file('### Added\n\n- A.\n\n### Fixed\n\n- F.');

describe('changelog merge', () => {
  test('reads the entries with their section, an entry over several lines whole', () => {
    expect(entries(file('### Added\n\n- A,\n  on two lines.\n\n- B.\n\n### Fixed\n\n- F.'))).toEqual([
      { section: '### Added', text: '- A,\n  on two lines.' },
      { section: '### Added', text: '- B.' },
      { section: '### Fixed', text: '- F.' },
    ]);
  });

  test("both sides' new entries kept, theirs in its own section after ours", () => {
    const ours = file('### Added\n\n- A.\n\n- Ours.\n\n### Fixed\n\n- F.');
    const theirs = file('### Added\n\n- A.\n\n- Theirs.\n\n### Fixed\n\n- F.\n\n- Their fix.');

    expect(merge(base, ours, theirs)).toBe(
      file('### Added\n\n- A.\n\n- Ours.\n\n- Theirs.\n\n### Fixed\n\n- F.\n\n- Their fix.'),
    );
  });

  test('a section written without blank lines between its entries stays so', () => {
    const tight = file('### Added\n\n- A,\n  on two lines.\n- B.\n\n### Fixed\n\n- F.');
    const theirs = tight.replace('- B.\n', '- B.\n- Theirs.\n');

    expect(merge(tight, tight, theirs)).toBe(theirs);
  });

  test('a section only theirs has is added', () => {
    const theirs = file('### Added\n\n- A.\n\n### Fixed\n\n- F.\n\n### Changed\n\n- C.');

    expect(merge(base, base, theirs)).toBe(file('### Added\n\n- A.\n\n### Fixed\n\n- F.\n\n### Changed\n\n- C.'));
  });

  test('an entry theirs rewrote replaces the old one, not added beside it', () => {
    const theirs = file('### Added\n\n- A, better said.\n\n### Fixed\n\n- F.');

    expect(merge(base, base, theirs)).toBe(theirs);
  });

  test('an entry both sides added is kept once', () => {
    const both = file('### Added\n\n- A.\n\n- Same.\n\n### Fixed\n\n- F.');

    expect(merge(base, both, both)).toBe(both);
  });

  test('a release on our side keeps their new entry in [Unreleased]', () => {
    const ours = file('', '- F.\n\n### Added\n\n- A.').replace('## [Unreleased]\n\n\n\n', '## [Unreleased]\n\n');
    const theirs = file('### Added\n\n- A.\n\n- Theirs.\n\n### Fixed\n\n- F.');

    expect(entries(merge(base, ours, theirs) ?? '')).toEqual([{ section: '### Added', text: '- Theirs.' }]);
  });

  test('their change outside [Unreleased] is left to git', () => {
    expect(
      merge(base, base, file('### Added\n\n- A.\n\n### Fixed\n\n- F.', '- An old fix, corrected.')),
    ).toBeUndefined();
  });
});
