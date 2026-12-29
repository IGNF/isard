/**
 * The map of a notebook's widget (anywidget): the page driven by messages (`page.ts`), its messages the widget's. The
 * Python side's options and layers are the widget's traits, its calls (a flight, a camera set) custom messages; the
 * camera where the map stops comes back as a trait, a click as a message.
 */
import { start, type Transport } from './page.ts';
import { type MapLayer, readToPage, type ToApp } from './protocol.ts';
import { WORKER_SHIM } from './worker-shim.ts';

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
const widgetTransport = (model: Model, listeners: (() => void)[], show: (error: string) => void): Transport => ({
  send: (message: ToApp) => {
    if (message.kind === 'moveend') {
      model.set('camera', message.camera);
      model.save_changes();

      return;
    }
    // Told in the browser's console too: a callback's output in Python does not reach the notebook
    if (message.kind === 'error' || message.kind === 'failed') console.error(`isard: ${message.message}`);
    if (message.kind === 'error') show(message.message);
    model.send(message);
  },
  listen: (on) => {
    const layers = () => on({ kind: 'layers', layers: model.get('layers') });
    const custom = (content: unknown) => {
      const message = readToPage(typeof content === 'string' ? content : JSON.stringify(content));

      if (message?.kind === 'call' || message?.kind === 'invoke' || message?.kind === 'replay') on(message);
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

/** Shows what went wrong over the map (no WebGPU, an option or a layer refused, the GPU lost): the last message, the
 * console keeps them all */
const errorBox = (container: HTMLElement) => {
  const box = document.createElement('div');

  box.setAttribute('role', 'alert');
  box.title = 'Click to close';
  box.onclick = () => box.remove();
  box.style.cssText =
    'position:absolute;left:8px;right:8px;top:8px;z-index:1;padding:8px 12px;border-radius:4px;background:#fff;color:#b00020;font:13px sans-serif;box-shadow:0 1px 4px #0006;cursor:pointer';

  return (error: string) => {
    box.textContent = `isard: ${error}`;
    // Appended now: the map may empty its container as it is made
    container.append(box);
  };
};

export default {
  render({ model, el }: { model: Model; el: HTMLElement }) {
    shimWorkers();

    const container = document.createElement('div');

    container.style.position = 'relative';
    container.style.width = '100%';
    container.style.height = model.get('height');
    el.append(container);

    const listeners: (() => void)[] = [];
    const stop = start(widgetTransport(model, listeners, errorBox(container)), container);

    return () => {
      listeners.forEach((off) => {
        off();
      });
      stop();
    };
  },
};
