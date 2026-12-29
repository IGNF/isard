import { afterEach, describe, expect, test } from 'bun:test';
import { fetchOk, request } from '../../src/util/fetch.ts';
import {
  allowedUrl,
  onRequestRules,
  requestInit,
  requestRules,
  setAllowedOrigins,
  setRequestHeaders,
} from '../../src/util/requests.ts';
import { setGlobals } from '../shared/fakes.ts';

afterEach(() => {
  requestRules().headers.forEach(([prefix]) => {
    setRequestHeaders(prefix);
  });
  setAllowedOrigins();
});

describe('setRequestHeaders', () => {
  test('a value that is not a text is made one, as `fetch` does: the modules take texts alone', () => {
    setRequestHeaders('https://data.geopf.fr/', { 'X-Version': 2 as never });
    expect(requestRules().headers).toEqual([['https://data.geopf.fr/', { 'X-Version': '2' }]]);
  });

  test('the rules of a URL merged, the longest prefix last; others untouched', () => {
    setRequestHeaders('https://data.geopf.fr/private/', { Authorization: 'Bearer b' });
    setRequestHeaders('https://data.geopf.fr/', { 'X-Client': 'junn', Authorization: 'Bearer a' });

    const headers = new Headers(requestInit('https://data.geopf.fr/private/wmts?x=1', { cache: 'reload' }).headers);

    expect(headers.get('Authorization')).toBe('Bearer b');
    expect(headers.get('X-Client')).toBe('junn');

    const init = { signal: new AbortController().signal };

    expect(requestInit('https://tile.example.org/1/2/3.png', init)).toBe(init);
  });

  test('a range kept with the headers; a token renewed; no headers stop the rule', () => {
    setRequestHeaders('https://s3.example.org/', { Authorization: 'Bearer 1' });

    const ranged = new Headers(
      requestInit('https://s3.example.org/a.copc.laz', { headers: { Range: 'bytes=0-9' } }).headers,
    );

    expect([ranged.get('Range'), ranged.get('Authorization')]).toEqual(['bytes=0-9', 'Bearer 1']);

    const seen: number[] = [];
    const stop = onRequestRules((rules) => seen.push(rules.headers.length));

    setRequestHeaders('https://s3.example.org/', { Authorization: 'Bearer 2' });
    expect(new Headers(requestInit('https://s3.example.org/x').headers).get('Authorization')).toBe('Bearer 2');
    setRequestHeaders('https://s3.example.org/');
    stop();
    setRequestHeaders('https://s3.example.org/', { Authorization: 'Bearer 3' });
    expect(seen).toEqual([1, 0]);
  });
});

describe('the prefix of setRequestHeaders', () => {
  const sent = (url: string) => new Headers(requestInit(url).headers).get('Authorization');

  test('a host given without its slash is that host alone, not one whose name starts with it', () => {
    setRequestHeaders('https://data.example.org', { Authorization: 'Bearer 1' });
    expect(sent('https://data.example.org/a')).toBe('Bearer 1');
    expect(sent('https://data.example.org.evil.test/a')).toBeNull();
  });

  test('a relative URL matches as its absolute one, a relative prefix too', () => {
    const restore = setGlobals({ document: { baseURI: 'https://app.example.org/map/' } });

    try {
      setRequestHeaders('https://app.example.org/private/', { Authorization: 'Bearer 1' });
      setRequestHeaders('/tiles/', { Authorization: 'Bearer 2' });
      expect(sent('/private/a.json')).toBe('Bearer 1');
      expect(sent('../tiles/0/0/0.png')).toBe('Bearer 2');
      expect(sent('https://app.example.org/tiles/0/0/0.png')).toBe('Bearer 2');
      expect(sent('a.json')).toBeNull();
    } finally {
      restore();
    }
  });
});

describe('setAllowedOrigins', () => {
  test('a request to another origin refused before it goes out, reported; the allowed ones, data: and blob: pass', async () => {
    const refused: string[] = [];

    setAllowedOrigins(['https://tiles.example.mil/', 'http://cache.example.mil:8080'], {
      onRefused: (url) => refused.push(url),
    });

    expect(requestRules().origins).toEqual(['https://tiles.example.mil', 'http://cache.example.mil:8080']);
    expect(allowedUrl('https://tiles.example.mil/a/0/0/0.png')).toBe(true);
    expect(allowedUrl('https://TILES.example.mil:443/b')).toBe(true);
    expect(allowedUrl('http://cache.example.mil:8080/x')).toBe(true);
    expect(allowedUrl('data:image/png;base64,AAAA')).toBe(true);
    expect(allowedUrl('https://tiles.openfreemap.org/styles/liberty')).toBe(false);
    expect(() => requestInit('https://www.gstatic.com/draco/x.js')).toThrow('outside the allowed origins');
    await expect(request('https://cdn.jsdelivr.net/npm/x')).rejects.toThrow('outside the allowed origins');
    await expect(fetchOk('https://s3.amazonaws.com/x.png')).rejects.toThrow('outside the allowed origins');
    expect(refused).toEqual([
      'https://tiles.openfreemap.org/styles/liberty',
      'https://www.gstatic.com/draco/x.js',
      'https://cdn.jsdelivr.net/npm/x',
      'https://s3.amazonaws.com/x.png',
    ]);
  });

  test('no origins: any again; the rules followed', () => {
    const seen: (string[] | undefined)[] = [];
    const stop = onRequestRules((rules) => seen.push(rules.origins));

    setAllowedOrigins(['https://tiles.example.mil']);
    setAllowedOrigins();
    stop();
    expect(allowedUrl('https://tiles.openfreemap.org/x')).toBe(true);
    expect(seen).toEqual([['https://tiles.example.mil'], undefined]);
  });

  test('a report that throws refuses all the same; the report kept when the origins are set again', () => {
    const refused: string[] = [];

    setAllowedOrigins(['https://tiles.example.mil'], {
      onRefused: (url) => {
        refused.push(url);
        throw new Error('the report failed');
      },
    });

    const error = console.error;

    console.error = () => undefined;
    try {
      expect(allowedUrl('https://tile.openstreetmap.org/0/0/0.png')).toBe(false);
      setAllowedOrigins(['https://tiles.example.mil', 'https://cache.example.mil']);
      expect(allowedUrl('https://s3.amazonaws.com/x.png')).toBe(false);
    } finally {
      console.error = error;
    }
    expect(refused).toEqual(['https://tile.openstreetmap.org/0/0/0.png', 'https://s3.amazonaws.com/x.png']);
  });

  test("the workers' channel is the page's own, named once, none without origins", () => {
    setAllowedOrigins(['https://tiles.example.mil']);

    const channel = requestRules().channel;

    expect(channel).toStartWith('isard-refused:');
    setAllowedOrigins(['https://cache.example.mil']);
    expect(requestRules().channel).toBe(channel);
    setAllowedOrigins();
    expect(requestRules().channel).toBeUndefined();
  });
});
