import { describe, expect, test } from 'bun:test';
import { expectedFiles, npmField, releaseFiles, remaining } from './release-state.ts';

const answer = (exitCode: number, stdout = '', stderr = '') => ({ exitCode, stdout, stderr });

describe('what npm and GitHub answer', () => {
  test('a version npm does not have is absent, by its 404 or by nothing printed', () => {
    expect(npmField(answer(1, '', "npm error code E404\nnpm error 404 'isard@99.0.0' is not in this registry."))).toBe(
      undefined,
    );
    expect(npmField(answer(0))).toBe(undefined);
    expect(npmField(answer(0, '2.38.1\n'))).toBe('2.38.1');
  });

  test('a registry that does not answer is an error, not an absence', () => {
    expect(() => npmField(answer(1, '', 'npm error code ENOTFOUND'))).toThrow('ENOTFOUND');
    expect(() => npmField(answer(1, '', 'npm error code E503'))).toThrow('E503');
  });

  test('a release GitHub does not have is absent, any other failure an error', () => {
    expect(releaseFiles(answer(1, '', 'release not found'))).toBe(undefined);
    expect(releaseFiles(answer(0, '{"assets":[{"name":"isard-linux-x64"}]}'))).toEqual(['isard-linux-x64']);
    expect(() => releaseFiles(answer(1, '', 'HTTP 502'))).toThrow('502');
  });
});

describe('what is left of a release', () => {
  const version = '2.40.0';
  const all = expectedFiles(version);

  test('not on npm: published whole', () => {
    expect(remaining({ version, commit: 'a', published: undefined, files: undefined })).toEqual({ step: 'publish' });
  });

  test('on npm from this commit without its GitHub release: the run made again finishes it', () => {
    expect(remaining({ version, commit: 'a', published: 'a', files: undefined })).toEqual({
      step: 'finish',
      create: true,
      files: all,
    });
  });

  test('its GitHub release lacking files: those only', () => {
    expect(remaining({ version, commit: 'a', published: 'a', files: all.slice(1) })).toEqual({
      step: 'finish',
      create: false,
      files: ['isard-2.40.0.cdx.json'],
    });
  });

  test('complete, or released by an older commit: nothing', () => {
    expect(remaining({ version, commit: 'a', published: 'a', files: all })).toEqual({ step: 'nothing' });
    expect(remaining({ version, commit: 'b', published: 'a', files: [] })).toEqual({ step: 'nothing' });
  });

  test('on npm from another commit without a release: not made from this one, whose code is another', () => {
    expect(remaining({ version, commit: 'b', published: 'a', files: undefined })).toEqual({
      step: 'stuck',
      commit: 'a',
    });
  });
});
