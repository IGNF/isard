/**
 * A page for React's DOM without a browser: the element it renders into, whose document makes elements of the same kind,
 * and a component mounted, given other props and unmounted. What a component writes in the page is kept as the stand-in
 * elements keep it (`../shared/fakes.ts`): neither layout nor events of React's own.
 */
import { act, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { FakeElement } from '../shared/fakes.ts';

Reflect.set(globalThis, 'IS_REACT_ACT_ENVIRONMENT', true);

/** The window as React's DOM reads it around a render: no event, no element with the focus */
const view = { event: undefined, devicePixelRatio: 1, HTMLIFrameElement: class {}, document: { activeElement: null } };

/** An element as React's DOM reads and fills it */
class PageElement extends FakeElement {
  readonly nodeType = 1;
  readonly namespaceURI = 'http://www.w3.org/1999/xhtml';
  readonly nodeName: string;

  constructor(tag: string) {
    super(tag.toUpperCase());
    this.nodeName = this.tagName;
  }

  removeChild(child: FakeElement): void {
    child.remove();
  }

  override get ownerDocument(): never {
    return pageDocument as never;
  }
}

const pageDocument = {
  nodeType: 9,
  defaultView: view,
  activeElement: null,
  head: new FakeElement('head'),
  createElement: (tag: string) => new PageElement(tag),
  addEventListener: () => undefined,
  removeEventListener: () => undefined,
};

/** A component on a page of its own: `render` gives it other props, `unmount` takes it off; both wait for its effects.
 * React's DOM reads the window's current event: a window is there for the time of each call, unless the test has one */
export const mounted = () => {
  const element = new PageElement('div');
  const root = createRoot(element as unknown as Element);
  const inPage = async (work: () => void): Promise<void> => {
    const own = Object.getOwnPropertyDescriptor(globalThis, 'window');

    if (!own) Reflect.set(globalThis, 'window', view);
    try {
      await act(async () => work());
    } finally {
      if (!own) Reflect.deleteProperty(globalThis, 'window');
    }
  };

  return {
    element,
    render: (node: ReactNode) => inPage(() => root.render(node)),
    unmount: () => inPage(() => root.unmount()),
  };
};
