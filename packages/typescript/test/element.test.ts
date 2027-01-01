/** `<isard-map>`: the map as a custom element, its attributes, events and life in the page (the browser's custom
 * element reactions called by hand on a fake element) */
import { describe, expect, spyOn, test } from 'bun:test';
import type { GeoMap } from '../src/map.ts';
import { FakeElement, type FakeEngine, setGlobals } from './shared/fakes.ts';
import { mapHarness } from './shared/map-harness.ts';

const { frames, downloads, forgetEngines } = await mapHarness();

/** HTMLElement as the custom element extends it: a fake element, in the page while it has a parent */
class FakeHTMLElement extends FakeElement {
  constructor() {
    super('isard-map');
  }

  get isConnected(): boolean {
    return this.parent !== undefined;
  }

  dispatchEvent(event: Event): boolean {
    this.dispatch(event.type, {
      detail: event instanceof CustomEvent ? event.detail : undefined,
      preventDefault: () => event.preventDefault(),
    });

    return !event.defaultPrevented;
  }
}

const defined = new Map<string, unknown>();

setGlobals({
  HTMLElement: FakeHTMLElement,
  customElements: { get: (tag: string) => defined.get(tag), define: (tag: string, c: unknown) => defined.set(tag, c) },
});

const { defineIsardMap, IsardMapElement } = await import('../src/element.ts');

type Element = InstanceType<typeof IsardMapElement>;

const page = new FakeElement('body');
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** An element with these attributes, put in the page (its `connectedCallback`), its map awaited */
const placed = async (attributes: Record<string, string> = {}): Promise<{ element: Element; map: GeoMap }> => {
  const element = new IsardMapElement();

  element.options = { basemap: 'none', hillshade: 0, attributionControl: false, workers: false };
  Object.entries(attributes).forEach(([name, value]) => {
    element.setAttribute(name, value);
  });
  page.append(element as unknown as FakeElement);
  element.connectedCallback();

  return { element, map: await element.ready };
};

const removed = async (element: Element): Promise<void> => {
  (element as unknown as FakeElement).remove();
  element.disconnectedCallback();
  await settle();
};

describe('<isard-map>', () => {
  test('registered once under its tag, its style in the page', () => {
    const head = (document as unknown as { head: FakeElement }).head;

    expect(defineIsardMap()).toBe(IsardMapElement);
    expect(defined.get('isard-map')).toBe(IsardMapElement);
    defineIsardMap();
    // A document without adopted style sheets (this test's): a <style>
    const sheets = head.children.filter((c) => c.dataset.isard === 'element:isard-map');

    expect(sheets).toHaveLength(1);
    expect(sheets[0]?.textContent).toContain(':where(isard-map)');
  });

  test('the attributes give the options at creation; isard-load and ready give the map', async () => {
    const loads: unknown[] = [];
    const element = new IsardMapElement();

    element.options = { basemap: 'none', hillshade: 0, attributionControl: false, workers: false, maxPitch: 60 };
    element.setAttribute('center', '2.35, 48.85');
    element.setAttribute('zoom', '12');
    element.setAttribute('pitch', 'not a number');
    element.setAttribute('max-pitch', '80');
    element.addEventListener('isard-load', (event) => loads.push(event.detail));
    page.append(element as unknown as FakeElement);
    element.connectedCallback();

    const map = await element.ready;

    expect(loads).toEqual([map]);
    expect(element.map).toBe(map);
    expect(map.getCamera()).toMatchObject({ center: [2.35, 48.85], zoom: 12, pitch: 0 });
    // The attribute over the option
    expect((map.engine as unknown as FakeEngine).last('setMaxPitch')).toEqual([80]);
    await removed(element);
  });

  test('an attribute changed: the camera moved, an option taken again', async () => {
    const { element, map } = await placed({ zoom: '10', terrain: 'false' });
    const engine = map.engine as unknown as FakeEngine;

    element.setAttribute('zoom', '14');
    element.attributeChangedCallback('zoom', '10', '14');
    expect(map.getCamera().zoom).toBe(14);
    element.setAttribute('max-zoom', '16');
    element.attributeChangedCallback('max-zoom', null, '16');
    expect(engine.last('setZoomRange')?.[1]).toBe(16);
    element.camera = { bearing: 30 };
    expect(element.camera?.bearing).toBe(30);
    await removed(element);
  });

  test("the map's events as isard-<event>, listened to once the page listens", async () => {
    const { element, map } = await placed();
    const ends: unknown[] = [];

    const on = spyOn(map, 'on');

    element.addEventListener('isard-moveend', (event) => ends.push(event.detail));
    element.addEventListener('isard-moveend', () => undefined);
    // Once for its event, none for the others (`hoverfeature` would pick at every move)
    expect(on.mock.calls.map(([type]) => type)).toEqual(['moveend']);
    map.setCamera({ zoom: 9 });
    frames.run();
    frames.run();
    expect(ends.at(-1)).toMatchObject({ zoom: 9 });
    await removed(element);
  });

  test('moved in the page, its map stays; out of it, destroyed, and a new one when it comes back', async () => {
    const { element, map } = await placed();

    (element as unknown as FakeElement).remove();
    element.disconnectedCallback();
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    await settle();
    expect(element.map).toBe(map);

    await removed(element);
    expect(element.map).toBeUndefined();

    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    expect(await element.ready).not.toBe(map);
    await removed(element);
  });

  test('options set in the task it entered the page are taken (a framework binding them after inserting it)', async () => {
    const element = new IsardMapElement();

    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    element.options = { basemap: 'none', hillshade: 0, attributionControl: false, workers: false, zoom: 7 };

    const map = await element.ready;

    expect(map.getCamera().zoom).toBe(7);
    await removed(element);
  });

  test("each attribute's text read as its option takes it: a number, a position, a flag or a name, text", async () => {
    const { GeoMap: MapClass } = await import('../src/map.ts');
    const create = spyOn(MapClass, 'create').mockRejectedValue(new Error('not made'));
    const element = new IsardMapElement();
    const texts: Record<string, string> = {
      center: '2.35,48.85',
      zoom: '12',
      pitch: 'not a number',
      bearing: ' ',
      'min-zoom': '3',
      'max-zoom': '18',
      'max-pitch': '80',
      background: '#123456',
      basemap: 'none',
      hillshade: '0.5',
      terrain: '',
      projection: 'mercator',
      quality: 'auto',
      'target-frame-rate': '30',
      preset: 'ign-3d',
    };

    Object.entries(texts).forEach(([name, value]) => {
      element.setAttribute(name, value);
    });
    element.addEventListener('isard-error', (event) => event.preventDefault());
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    await expect(element.ready).rejects.toThrow('not made');
    expect(create.mock.calls[0]?.[1]).toEqual({
      center: [2.35, 48.85],
      zoom: 12,
      minZoom: 3,
      maxZoom: 18,
      maxPitch: 80,
      background: '#123456',
      basemap: 'none',
      hillshade: 0.5,
      terrain: true,
      projection: 'mercator',
      quality: 'auto',
      targetFrameRate: 30,
      preset: 'ign-3d',
    });
    element.setAttribute('terrain', 'ign');
    element.setAttribute('center', '2.35');
    create.mockClear();
    (element as unknown as FakeElement).remove();
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    await expect(element.ready).rejects.toThrow('not made');
    expect(create.mock.calls[0]?.[1]).toMatchObject({ terrain: 'ign' });
    expect(create.mock.calls[0]?.[1]).not.toHaveProperty('center');
    create.mockRestore();
    (element as unknown as FakeElement).remove();
  });

  test('a map that fails: isard-error, ready rejected', async () => {
    const errors: unknown[] = [];
    const element = new IsardMapElement();

    forgetEngines();
    downloads.status = 404;
    element.options = { basemap: 'none', webgpuWasmUrl: 'engine.wasm' };
    element.addEventListener('isard-error', (event) => {
      errors.push(event.detail);
      event.preventDefault();
    });
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    await expect(element.ready).rejects.toThrow('404');
    expect(errors).toHaveLength(1);
    // The shape of the map's own `error` event
    expect(errors[0]).toMatchObject({ error: expect.any(Error), message: expect.stringContaining('404') });
    downloads.status = 200;
    (element as unknown as FakeElement).remove();
  });
});

describe('<isard-map> changed while its map is made, or after it failed', () => {
  test("an attribute and the camera set meanwhile are the map's once there", async () => {
    const element = new IsardMapElement();

    element.options = { basemap: 'none', hillshade: 0, attributionControl: false, workers: false };
    element.setAttribute('zoom', '4');
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    // What `connectedCallback` waits for, then the creation under way
    await Promise.resolve();
    element.setAttribute('zoom', '9');
    element.attributeChangedCallback('zoom', '4', '9');
    element.camera = { bearing: 30 };

    const map = await element.ready;

    expect(map.getCamera()).toMatchObject({ zoom: 9, bearing: 30 });
    await removed(element);
  });

  test("put back in the page after a failure: `ready` is the new map's", async () => {
    const { GeoMap: MapClass } = await import('../src/map.ts');
    const create = spyOn(MapClass, 'create').mockRejectedValueOnce(new Error('not made'));
    const element = new IsardMapElement();

    element.options = { basemap: 'none', hillshade: 0, attributionControl: false, workers: false };
    element.addEventListener('isard-error', (event) => event.preventDefault());
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    await expect(element.ready).rejects.toThrow('not made');
    await removed(element);
    page.append(element as unknown as FakeElement);
    element.connectedCallback();
    expect((await element.ready).getCamera()).toBeDefined();
    create.mockRestore();
    await removed(element);
  });

  test('an event no longer listened to is no longer asked of the map', async () => {
    const { element, map } = await placed();
    const on = spyOn(map, 'on');
    const off = { calls: 0 };

    on.mockImplementation(() => () => {
      off.calls += 1;
    });

    const [first, second] = [() => undefined, () => undefined];

    element.addEventListener('isard-hoverfeature', first);
    element.addEventListener('isard-hoverfeature', second);
    expect(on).toHaveBeenCalledTimes(1);
    element.removeEventListener('isard-hoverfeature', first);
    expect(off.calls).toBe(0);
    element.removeEventListener('isard-hoverfeature', second);
    expect(off.calls).toBe(1);
    on.mockRestore();
    await removed(element);
  });

  /** The map's own listeners as the element gives them, told by hand, and how many it let go of */
  const listening = (map: GeoMap) => {
    const heard = new Set<(detail: unknown) => void>();
    const off = { calls: 0 };

    spyOn(map, 'on').mockImplementation(((_: string, listener: (detail: unknown) => void) => {
      heard.add(listener);

      return () => {
        off.calls += 1;
        heard.delete(listener);
      };
    }) as unknown as typeof map.on);

    const tell = () => {
      heard.forEach((listener) => {
        listener({});
      });
    };

    return { off, tell };
  };

  test('a listener added while a `once` one is told hears the next event, not this one', async () => {
    const { element, map } = await placed();
    const { off, tell } = listening(map);
    const told: string[] = [];
    const next = () => told.push('next');

    element.addEventListener(
      'isard-hoverfeature',
      () => {
        if (told.length === 0) element.addEventListener('isard-hoverfeature', next, { once: true });
        told.push('first');
      },
      { once: true },
    );
    tell();
    expect(told).toEqual(['first']);
    expect(off.calls).toBe(0);
    tell();
    expect(told).toContain('next');
    expect(off.calls).toBe(1);
    await removed(element);
  });

  test("a signal aborted takes away its own registration, not the same listener's given again", async () => {
    const { element, map } = await placed();
    const on = spyOn(map, 'on');
    const off = { calls: 0 };
    const listener = () => undefined;
    const controller = new AbortController();

    on.mockImplementation(() => () => {
      off.calls += 1;
    });
    element.addEventListener('isard-hoverfeature', listener, { signal: controller.signal });
    element.removeEventListener('isard-hoverfeature', listener);
    element.addEventListener('isard-hoverfeature', listener);
    expect(off.calls).toBe(1);
    controller.abort();
    expect(off.calls).toBe(1);
    on.mockRestore();
    await removed(element);
  });

  test('options given as null are none, as in the DOM', async () => {
    const { element } = await placed();
    const none = null as unknown as undefined;
    const listener = () => undefined;

    expect(() => element.addEventListener('isard-moveend', listener, none)).not.toThrow();
    expect(() => element.removeEventListener('isard-moveend', listener, none)).not.toThrow();
    await removed(element);
  });
});
