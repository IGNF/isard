/**
 * The map an example's Python made, replayed without a kernel: the widget's script (copied next to this file by the
 * documentation's build) given a model whose traits are the snapshot's (state.json) and whose calls, sent to the page
 * once the map is there, are those the Python made.
 */
import widget from './widget.js';

const state = await (await fetch('state.json')).json();
const listeners = new Map();
const model = {
  get: (name) => state[name],
  set: () => undefined,
  save_changes: () => undefined,
  on: (event, callback) => listeners.set(event, [...(listeners.get(event) ?? []), callback]),
  off: () => undefined,
  send: (message) => {
    // The map is there: the calls the Python made, as the kernel sends them then
    if (message.kind === 'ready') {
      state.messages.forEach((m) => {
        (listeners.get('msg:custom') ?? []).forEach((callback) => {
          callback(m);
        });
      });
    }
  },
};

widget.render({ model, el: document.getElementById('map') });
