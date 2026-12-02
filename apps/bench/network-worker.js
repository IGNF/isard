// A worker's downloads counted and told to the page on the `bench-network` channel (src/network.ts), as the page's
// own: for an engine that tells no loading state (Horizon)
const channel = new BroadcastChannel('bench-network');
const send = XMLHttpRequest.prototype.send;
const open = XMLHttpRequest.prototype.open;
const urls = new WeakMap();

XMLHttpRequest.prototype.open = function (method, url, ...rest) {
  urls.set(this, String(url));
  Reflect.apply(open, this, [method, url, ...rest]);
};
XMLHttpRequest.prototype.send = function (body) {
  channel.postMessage({ started: urls.get(this) ?? '' });
  this.addEventListener('loadend', () => channel.postMessage({ ended: urls.get(this) ?? '' }), { once: true });

  return send.call(this, body);
};
