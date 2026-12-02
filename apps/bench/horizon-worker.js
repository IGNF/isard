// Horizon's threads (Emscripten's pthread workers) start here instead of in hrz_core.js: their downloads counted
// first, then the engine's runtime as usual. Static imports, evaluated in this order and at once: a dynamic one would
// let Emscripten's first messages to the thread arrive before it listens
import './network-worker.js';
import './dist/horizon/hrz_core.js';
