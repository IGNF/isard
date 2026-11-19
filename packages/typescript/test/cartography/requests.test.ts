import { describe, expect, test } from 'bun:test';
import { TileRequests } from '../../src/cartography/vectortiles/requests.ts';

describe('tile requests', () => {
  test('a view waits for its tiles asked for by an earlier update too', async () => {
    const requests = new TileRequests();
    const used: string[] = [];
    let answer = (_: string) => {};
    // Asked for by an earlier update, answered later
    const late = new Promise<string>((resolve) => {
      answer = resolve;
    });

    void requests.ask(
      '15/1/1',
      () => late,
      (a) => used.push(a),
    );

    let done = false;
    const waited = requests.answered(['15/1/1', '15/1/2']).then(() => {
      done = true;
    });

    await Promise.resolve();
    expect(done).toBe(false);
    answer('15/1/1');
    await waited;
    expect(used).toEqual(['15/1/1']);
    // Nothing pending: at once
    await requests.answered(['15/1/1']);
  });

  test('a tile dropped while asked for does not hold the view', async () => {
    const requests = new TileRequests();

    void requests.ask(
      '15/1/1',
      (signal) => new Promise((_, reject) => signal.addEventListener('abort', () => reject(new Error('aborted')))),
      () => undefined,
    );
    requests.drop('15/1/1');
    await requests.answered(['15/1/1']);
    expect(requests.has('15/1/1')).toBe(false);
  });

  test('tiles that failed are asked for again after a pause, once for all of them, without a move', async () => {
    const requests = new TileRequests();
    const updates: number[] = [];

    requests.retryWith(() => updates.push(Date.now()));
    await Promise.all(
      ['15/1/1', '15/1/2'].map((k) =>
        requests.ask(
          k,
          () => Promise.reject(new Error('network')),
          () => undefined,
        ),
      ),
    );
    expect(requests.has('15/1/1')).toBe(false);
    expect(updates).toHaveLength(0);
    await new Promise((resolve) => setTimeout(resolve, 1100));
    expect(updates).toHaveLength(1);
  });

  test('a tile dropped is not asked for again', async () => {
    const requests = new TileRequests();
    const updates: number[] = [];

    requests.retryWith(() => updates.push(Date.now()));

    const asked = requests.ask(
      '15/1/1',
      (signal) => new Promise((_, reject) => signal.addEventListener('abort', () => reject(new Error('aborted')))),
      () => undefined,
    );

    requests.drop('15/1/1');
    await asked;
    await new Promise((resolve) => setTimeout(resolve, 1100));
    expect(updates).toHaveLength(0);
  });
});
