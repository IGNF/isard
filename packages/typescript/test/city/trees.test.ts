import { describe, expect, test } from 'bun:test';
import { treeKind } from '../../src/city/trees.ts';

describe('trees at points', () => {
  test("a tree's kind from its leaf type, else its genus", () => {
    expect(treeKind({ leaf_type: 'needleleaved' })).toBe('conifer');
    expect(treeKind({ leaf_type: 'broadleaved', genre: 'Pinus' })).toBe('broadleaved');
    expect(treeKind({ genre: 'Pinus', espece: 'nigra' })).toBe('conifer');
    expect(treeKind({ genus: 'Cedrus' })).toBe('conifer');
    expect(treeKind({ species: 'Platanus x hispanica' })).toBe('broadleaved');
    expect(treeKind({})).toBe('broadleaved');
  });
});
