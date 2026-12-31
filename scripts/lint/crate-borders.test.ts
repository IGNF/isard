/** The borders Cargo does not see: a forbidden crate, a module of the engine against its direction, a file read */
import { expect, test } from 'bun:test';
import { engineProblems, forbiddenDependencies, outsideAccess } from './crate-borders.ts';

test('the layers may not depend on the services; their tests may', () => {
  const services = 'isard-services = { path = "../services" }';

  expect(forbiddenDependencies('layers', `[dependencies]\n${services}`)).toEqual([
    'crates/domain/layers depends on services: pass what it needs as a value or a port',
  ]);
  expect(forbiddenDependencies('layers', `[dev-dependencies]\n${services}`)).toEqual([]);
  expect(forbiddenDependencies('layers', '[dependencies]\nisard-map = { path = "../map" }')).toEqual([]);
});

test("the engine's modules import in their direction; another crate is not a module", () => {
  const inOrder = { formats: [], scene: ['formats', 'isard_rhi'], renderer: ['formats', 'scene'] };

  expect(engineProblems(inOrder)).toEqual([]);
  expect(engineProblems({ ...inOrder, scene: ['renderer'] })).toEqual([
    'crates/technique/graphic-engine/src: scene imports renderer, it may import formats',
  ]);
});

test('a new module of the engine is given its direction', () => {
  expect(engineProblems({ clouds: [] })).toEqual([
    'crates/technique/graphic-engine/src: clouds is not in `ENGINE_MODULES`: say what it may import',
  ]);
});

test('a file or a request named in a source, alone or in a group; not in a comment nor a unit test', () => {
  expect(outsideAccess('let bytes = std::fs::read(path)?;\nlet answer = ureq::get(url);')).toEqual(['std::fs', 'ureq']);
  expect(outsideAccess('use std::{collections::HashMap, fs, net::TcpStream};')).toEqual(['std::fs', 'std::net']);
  expect(outsideAccess('use std::{fmt, rc::Rc};\n// std::fs is not for here')).toEqual([]);
  expect(outsideAccess('#[cfg(test)]\nmod tests {\n    use std::fs;\n}')).toEqual([]);
});
