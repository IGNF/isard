/**
 * The engine as the map calls it while it is ported to wgpu (#146): the methods of the engine on wgpu, and those of the
 * WebGL2 engine not ported yet with their signatures as they were (a method of both takes either). At the switch, the
 * engine on wgpu's alone.
 */
import type { Engine as WebGl2Engine } from './wasm/isard.js';
import type { Engine as GpuEngine } from './wasm/isard_webgpu.js';

export type Engine = GpuEngine & WebGl2Engine;
