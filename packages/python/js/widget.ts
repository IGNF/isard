/**
 * The map of a notebook's widget (anywidget): the page of `isard-react-native` (`page.ts`), its messages the widget's
 * instead of a WebView's. The Python side's options and layers are the widget's traits, its calls (a flight, a
 * camera set) custom messages; the camera where the map stops comes back as a trait, a click as a message.
 */
import { WORKER_SHIM } from '../../react-native/src/html.ts';
import { start, type Transport } from '../../react-native/src/page.ts';
import { type MapLayer, readToPage, type ToApp } from '../../react-native/src/protocol.ts';

/** What the widget's model gives the view (anywidget's `AnyModel`, the part used) */
interface Model {
  get(name: 'options'): Record<string, unknown>;
  get(name: 'layers'): MapLayer[];
  get(name: 'height'): string;
  set(name: 'camera', value: unknown): void;
  save_changes(): void;
  on(event: string, callback: (message: unknown) => void): void;
  off(event: string, callback: (message: unknown) => void): void;
  send(content: unknown): void;
}

/** isard's workers started from jsDelivr, another origin than the notebook's (once in the page) */
const shimWorkers = () => {
  if (document.querySelector('script[data-isard-workers]')) return;

  const script = document.createElement('script');

  script.dataset.isardWorkers = '';
  script.textContent = WORKER_SHIM;
  document.head.append(script);
};

/** The widget's messages as the page's transport: the traits and the custom messages both ways */
const widgetTransport = (model: Model, listeners: (() => void)[]): Transport => ({
  send: (message: ToApp) => {
    if (message.kind === 'moveend') {
      model.set('camera', message.camera);
      model.save_changes();

      return;
    }
    // Told in the browser's console too: a callback's output in Python does not reach the notebook
    if (message.kind === 'error' || message.kind === 'failed') console.error(`isard: ${message.message}`);
    model.send(message);
  },
  listen: (on) => {
    const layers = () => on({ kind: 'layers', layers: model.get('layers') });
    const custom = (content: unknown) => {
      const message = readToPage(typeof content === 'string' ? content : JSON.stringify(content));

      if (message?.kind === 'call' || message?.kind === 'invoke') on(message);
    };

    model.on('change:layers', layers);
    model.on('msg:custom', custom);
    listeners.push(
      () => model.off('change:layers', layers),
      () => model.off('msg:custom', custom),
    );
    on({ kind: 'init', options: model.get('options'), layers: model.get('layers') });
  },
});

export default {
  render({ model, el }: { model: Model; el: HTMLElement }) {
    shimWorkers();

    const container = document.createElement('div');

    container.style.position = 'relative';
    container.style.width = '100%';
    container.style.height = model.get('height');
    el.append(container);

    const listeners: (() => void)[] = [];
    const stop = start(widgetTransport(model, listeners), container);

    return () => {
      listeners.forEach((off) => {
        off();
      });
      stop();
    };
  },
};
