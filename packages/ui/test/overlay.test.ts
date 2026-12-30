/** Markers and popups on a map: where their element stands, the stem of a raised marker, its drag, what opens and closes
 * a popup. The stand-in elements have no layout: what the browser draws of them is the visual tests' */
import { describe, expect, mock, test } from 'bun:test';
import type { Anchor } from 'isard';
import { FakeElement, type FakeEngine } from '../../typescript/test/shared/fakes.ts';
import { mapHarness } from '../../typescript/test/shared/map-harness.ts';
import type { MarkerEvent } from '../src/overlay.ts';

const { frames, create } = await mapHarness();
const { Marker, Popup } = await import('../src/overlay.ts');

/** A map on which a degree is 10 pixels, right and down, and a metre of height one pixel up: the inverse of the
 * stand-in engine's `ground` */
const flatMap = async () => {
  const made = await create();

  made.engine.projecting = (lon, lat, height) => [lon * 10, lat * 10 - height];

  return made;
};

/** An overlay's element as the stand-in it is */
const shown = (overlay: { getElement(): HTMLElement }) => overlay.getElement() as unknown as FakeElement;
const own = () => new FakeElement('div') as unknown as HTMLElement;

/** A pointer's event at a place of the canvas, its propagation watched */
const pointer = (clientX: number, clientY: number) => ({
  pointerId: 1,
  button: 0,
  clientX,
  clientY,
  stopPropagation: mock(() => undefined),
});
/** A click as a marker listens to it */
const click = () => ({ stopImmediatePropagation: mock(() => undefined) });

describe('where an overlay stands', () => {
  // The part of the element named by the anchor on the position: the element shifted by its own size, left and up
  const shifts: [Anchor, string][] = [
    ['center', '-50%, -50%'],
    ['top', '-50%, 0'],
    ['bottom', '-50%, -100%'],
    ['left', '0, -50%'],
    ['right', '-100%, -50%'],
    ['top-left', '0, 0'],
    ['top-right', '-100%, 0'],
    ['bottom-left', '0, -100%'],
    ['bottom-right', '-100%, -100%'],
  ];

  test.each(shifts)('anchored by its %s, a marker and a popup', async (anchor, shift) => {
    const { map } = await flatMap();
    const marker = new Marker({ element: own(), anchor }).setLonLat([20, 30]).addTo(map);
    const popup = new Popup({ anchor }).setLonLat([20, 30]).addTo(map);

    expect(shown(marker).style.transform).toBe(`translate(200px, 300px) translate(${shift})`);
    expect(shown(popup).style.transform).toBe(`translate(200px, 300px) translate(${shift})`);
  });

  test('without an anchor: the pin by its tip, an element of the application by its center, a popup above', async () => {
    const { map } = await flatMap();

    expect(shown(new Marker().addTo(map)).style.transform).toEndWith('translate(-50%, -100%)');
    expect(shown(new Marker({ element: own() }).addTo(map)).style.transform).toEndWith('translate(-50%, -50%)');
    expect(shown(new Popup().addTo(map)).style.transform).toEndWith('translate(-50%, -100%)');
  });

  test('shifted by its offset, on whole pixels; placed again as the camera moves', async () => {
    const { map, engine } = await flatMap();
    const marker = new Marker({ element: own(), offset: [3, -4] }).setLonLat([20.04, 30]).addTo(map);

    expect(shown(marker).style.transform).toStartWith('translate(203px, 296px)');
    engine.projecting = () => [50, 60];
    map.requestRender();
    frames.flush();
    expect(shown(marker).style.transform).toStartWith('translate(53px, 56px)');
  });

  test('hidden 500 pixels out of the canvas and behind the camera, then shown with the display it had', async () => {
    const { map, engine } = await flatMap();
    const element = own();

    element.style.display = 'flex';

    const marker = new Marker({ element }).setLonLat([-49, 0]).addTo(map);

    expect(element.style.display).toBe('flex');
    marker.setLonLat([-51, 0]);
    expect(element.style.display).toBe('none');
    marker.setLonLat([0, 0]);
    expect(element.style.display).toBe('flex');
    // The position behind the camera: no point on the screen
    engine.projecting = undefined;
    marker.setLonLat([1, 1]);
    expect(element.style.display).toBe('none');
  });
});

describe('the stem of a raised marker', () => {
  const stemOf = (marker: InstanceType<typeof Marker>) => {
    const stem = shown(marker).children.find((child) => child.className === 'isard-marker-stem');

    if (!stem) throw new Error('no stem');

    return stem;
  };
  /** The turn of a stem, radians: 0 straight down the screen */
  const turn = (stem: FakeElement) => Number.parseFloat(stem.style.transform?.replace('rotate(', '') ?? '');

  test('from the marker down to the ground, or to what it stands on; none on the ground', async () => {
    const { map } = await flatMap();
    const marker = new Marker({ height: 80 }).setLonLat([20, 30]).addTo(map);
    const stem = stemOf(marker);

    expect(shown(marker).style.transform).toStartWith('translate(200px, 220px)');
    expect(stem.style.height).toBe('80px');
    expect(turn(stem)).toBeCloseTo(0, 9);
    // On a roof 30 m high
    marker.setHeight(80, 30);
    expect(stem.style.height).toBe('50px');
    marker.setHeight(30, 30);
    expect(stem.style.display).toBe('none');
    marker.setHeight(0);
    expect(stem.style.display).toBe('none');
  });

  test('turned towards the ground where the view leans', async () => {
    const { map, engine } = await flatMap();

    // A metre up is a pixel to the right: the ground straight to the left of the marker
    engine.projecting = (lon, lat, height) => [lon * 10 + height, lat * 10];

    const stem = stemOf(new Marker({ height: 40 }).setLonLat([20, 30]).addTo(map));

    expect(stem.style.height).toBe('40px');
    expect(turn(stem)).toBeCloseTo(Math.PI / 2, 9);
  });

  test("starts at the marker's anchor", () => {
    const at = (anchor: Anchor) => {
      const { left, top } = stemOf(new Marker({ element: own(), anchor })).style;

      return [left, top];
    };

    expect(at('bottom')).toEqual(['50%', '100%']);
    expect(at('top-left')).toEqual(['0', '0']);
    expect(at('right')).toEqual(['100%', '50%']);
  });
});

describe('the drag of a marker', () => {
  /** A draggable marker at [20, 30] (200 px, 300 px), and what it told of its drag */
  const draggable = async (options: { height?: number } = {}) => {
    const { map, engine } = await flatMap();
    const marker = new Marker({ draggable: true, ...options }).setLonLat([20, 30]).addTo(map);
    const told: [string, MarkerEvent['lonLat']][] = [];

    (['dragstart', 'drag', 'dragend'] as const).forEach((type) => {
      marker.on(type, ({ lonLat }) => told.push([type, lonLat]));
    });

    return { map, engine, marker, told, element: shown(marker) };
  };

  test('the spot grabbed stays under the pointer; the map does not pan', async () => {
    const { engine, marker, told, element } = await draggable();
    const down = pointer(205, 290);

    // Grabbed 5 px right of and 10 px over its position
    element.dispatch('pointerdown', down);
    expect(down.stopPropagation).toHaveBeenCalledTimes(1);
    element.dispatch('pointermove', pointer(255, 390));
    element.dispatch('pointerup', pointer(255, 390));
    expect(told).toEqual([
      ['dragstart', [20, 30]],
      ['drag', [25, 40]],
      ['dragend', [25, 40]],
    ]);
    expect(marker.getLonLat()).toEqual([25, 40]);
    expect(element.style.transform).toStartWith('translate(250px, 400px)');
    expect(engine.args('drag')).toEqual([]);
  });

  test('a raised marker follows by its position on the ground', async () => {
    const { marker, element } = await draggable({ height: 80 });

    element.dispatch('pointerdown', pointer(200, 220));
    element.dispatch('pointermove', pointer(300, 220));
    expect(marker.getLonLat()).toEqual([30, 30]);
  });

  test('a press that moves less than 3 pixels is a click: the popup opens; the click ending a drag does not', async () => {
    const { marker, told, element } = await draggable();
    const popup = new Popup();

    marker.setPopup(popup);
    element.dispatch('pointerdown', pointer(200, 300));
    element.dispatch('pointermove', pointer(202, 301));
    element.dispatch('pointerup', pointer(202, 301));
    element.dispatch('click', click());
    expect(told).toEqual([]);
    expect(popup.isOpen()).toBe(true);
    element.dispatch('click', click());
    expect(popup.isOpen()).toBe(false);

    const ending = click();

    element.dispatch('pointerdown', pointer(200, 300));
    element.dispatch('pointermove', pointer(240, 300));
    element.dispatch('pointerup', pointer(240, 300));
    element.dispatch('click', ending);
    expect(popup.isOpen()).toBe(false);
    expect(ending.stopImmediatePropagation).toHaveBeenCalledTimes(1);
  });

  test('not draggable, or by another button: the marker stays', async () => {
    const { marker, told, element } = await draggable();

    element.dispatch('pointerdown', { ...pointer(200, 300), button: 2 });
    element.dispatch('pointermove', pointer(300, 300));
    marker.setDraggable(false);
    element.dispatch('pointerdown', pointer(200, 300));
    element.dispatch('pointermove', pointer(300, 300));
    expect(told).toEqual([]);
    expect(marker.getLonLat()).toEqual([20, 30]);
  });

  test('a pointer over the sky leaves it where it was', async () => {
    const { map, marker, told, element } = await draggable();

    map.unproject = () => undefined;
    element.dispatch('pointerdown', pointer(200, 300));
    element.dispatch('pointermove', pointer(300, 0));
    expect(told).toEqual([]);
    expect(marker.getLonLat()).toEqual([20, 30]);
  });
});

describe('a popup', () => {
  /** The popup's element is among those shown over the map */
  const onMap = (popup: InstanceType<typeof Popup>) => shown(popup).parent !== undefined;

  test('closed by a click on the map, but not by the click that opened it', async () => {
    const { map } = await flatMap();
    const popup = new Popup();
    const at = { point: [1, 1] as [number, number], lonLat: undefined };
    const off = map.on('click', () => popup.addTo(map));

    map.emit('click', at);
    off();
    expect(onMap(popup)).toBe(true);
    await Promise.resolve();
    map.emit('click', at);
    expect(popup.isOpen()).toBe(false);
    expect(onMap(popup)).toBe(false);
  });

  test('kept open by `closeOnClick: false`, closed by its button; told once each', async () => {
    const { map } = await flatMap();
    const popup = new Popup({ closeOnClick: false }).setText('Hello');
    const told: string[] = [];
    const content = shown(popup).children.find((child) => child.className === 'isard-popup-content');

    popup.on('open', () => told.push('open'));
    popup.on('close', () => told.push('close'));
    popup.addTo(map);
    await Promise.resolve();
    map.emit('click', { point: [1, 1], lonLat: undefined });
    expect(popup.isOpen()).toBe(true);
    // The text, then the button, still there after the content was set
    expect(content?.children.map((child) => child.textContent)).toEqual(['Hello', '×']);
    content?.children[1]?.dispatch('click');
    popup.remove();
    expect(told).toEqual(['open', 'close']);
  });

  test("a marker's: at its position and height, following it, gone with it", async () => {
    const { map } = await flatMap();
    const popup = new Popup();
    const marker = new Marker({ height: 80 }).setLonLat([20, 30]).setPopup(popup).addTo(map);

    marker.togglePopup();
    expect(shown(popup).style.transform).toStartWith('translate(200px, 220px)');
    marker.setLonLat([25, 30]);
    expect(shown(popup).style.transform).toStartWith('translate(250px, 220px)');
    marker.setHeight(20);
    expect(shown(popup).style.transform).toStartWith('translate(250px, 280px)');
    marker.remove();
    expect(popup.isOpen()).toBe(false);
    expect(onMap(popup)).toBe(false);
  });

  test('reached and opened with the keyboard: Enter or Space on the marker, not on a button inside it', async () => {
    const { map } = await flatMap();
    const popup = new Popup();
    const marker = new Marker().setPopup(popup).addTo(map);
    const element = shown(marker);

    expect(element.tabIndex).toBe(0);
    expect(element.getAttribute('role')).toBe('button');
    element.dispatch('keydown', { key: 'Enter', target: element });
    expect(popup.isOpen()).toBe(true);
    element.dispatch('keydown', { key: ' ', target: element });
    expect(popup.isOpen()).toBe(false);
    element.dispatch('keydown', { key: 'Enter', target: new FakeElement('button') });
    element.dispatch('keydown', { key: 'a', target: element });
    expect(popup.isOpen()).toBe(false);
  });
});

test('an overlay moves to another map: off the first, its popup closed', async () => {
  const [first, second] = [await flatMap(), await flatMap()];
  const popup = new Popup();
  const marker = new Marker().setPopup(popup).addTo(first.map);
  const engine: FakeEngine = second.engine;

  marker.togglePopup();
  engine.projecting = () => [7, 8];
  marker.addTo(second.map);
  expect(popup.isOpen()).toBe(false);
  expect(shown(marker).style.transform).toStartWith('translate(7px, 8px)');
  // The first map's frames no longer place it
  first.map.requestRender();
  frames.flush();
  expect(shown(marker).style.transform).toStartWith('translate(7px, 8px)');
});
