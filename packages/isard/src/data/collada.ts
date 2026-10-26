/**
 * COLLADA (`.dae`: SketchUp's, Blender's, the BIM tools' exports) to a glTF binary, for `map.addModels({ data })`: its
 * meshes (triangles, polylists, polygons) where its scene's nodes put them, in metres (its `unit`) and with its up
 * axis turned to glTF's; its materials' diffuse colors, transparencies and textures. Lights, cameras, animations and
 * skins are left out; normals too (the models are shaded by their faces).
 */

import { bounds, glbOf } from '../util/gltf.ts';
import { child, children, childText, parseXml, type XmlElement } from './xml.ts';

/** A 4×4 matrix, column-major (as glTF's) */
type Matrix = number[];

const IDENTITY: Matrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];

/** To glTF's axes (y up) from a document's up axis: Z_UP's (x, y, z) is (x, z, -y), X_UP's (-y, x, z) */
const UP_AXES: Record<string, Matrix> = {
  Y_UP: IDENTITY,
  Z_UP: [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1],
  X_UP: [0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
};

/** `a × b` */
const multiply = (a: Matrix, b: Matrix): Matrix =>
  IDENTITY.map((_, i) => {
    const [column, row] = [Math.floor(i / 4), i % 4];

    return [0, 1, 2, 3].reduce((sum, k) => sum + (a[k * 4 + row] ?? 0) * (b[column * 4 + k] ?? 0), 0);
  });

/** The numbers of an element's text */
const numbers = (element: XmlElement | undefined): number[] =>
  (element?.text ?? '')
    .trim()
    .split(/\s+/)
    .filter((s) => s !== '')
    .map(Number);

/** A node's transform: its `matrix`, `translate`, `rotate` and `scale` children in their order */
const transformOf = (node: XmlElement): Matrix =>
  node.children.reduce((m, t) => {
    const v = numbers(t);
    const [x = 0, y = 0, z = 0, w = 0] = v;

    if (t.name === 'matrix' && v.length === 16) {
      // Row-major in COLLADA
      return multiply(
        m,
        IDENTITY.map((_, i) => v[(i % 4) * 4 + Math.floor(i / 4)] ?? 0),
      );
    }
    if (t.name === 'translate') return multiply(m, [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]);
    if (t.name === 'scale') return multiply(m, [x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1]);
    if (t.name === 'rotate') {
      const length = Math.hypot(x, y, z) || 1;
      const [ax, ay, az] = [x / length, y / length, z / length];
      const [c, s] = [Math.cos((w * Math.PI) / 180), Math.sin((w * Math.PI) / 180)];
      const k = 1 - c;

      return multiply(m, [
        ...[c + ax * ax * k, ay * ax * k + az * s, az * ax * k - ay * s, 0],
        ...[ax * ay * k - az * s, c + ay * ay * k, az * ay * k + ax * s, 0],
        ...[ax * az * k + ay * s, ay * az * k - ax * s, c + az * az * k, 0],
        ...[0, 0, 0, 1],
      ]);
    }

    return m;
  }, IDENTITY);

/** A material as glTF takes it: its color (RGBA, linear as COLLADA's) and its texture's image, if any */
interface Material {
  color: [number, number, number, number];
  image?: string;
}

/** A primitive of the output: its positions (glTF axes, metres), texture coordinates, triangles and material */
interface Primitive {
  positions: number[];
  uvs: number[];
  indices: number[];
  material: number;
}

/** What `parseCollada` reads besides the document: the bytes of its textures by their path in it */
export interface ColladaImages {
  [path: string]: Uint8Array;
}

/** The paths of the images a COLLADA document uses (its `library_images`), to fetch before `parseCollada` */
export const colladaImages = (source: string): string[] => {
  return children(child(parseXml(source), 'library_images'), 'image')
    .map((image) => (childText(image, 'init_from') ?? childText(child(image, 'init_from'), 'ref') ?? '').trim())
    .filter((path) => path !== '');
};

/**
 * A COLLADA document as a glTF binary, its front +Z and its feet at its origin as its scene puts them; `images`: its
 * textures' bytes by their path in it (`colladaImages`), the materials without theirs taking their color
 */
export const parseCollada = (source: string, images: ColladaImages = {}): Uint8Array<ArrayBuffer> => {
  const root = parseXml(source);

  if (root.name !== 'COLLADA') throw new Error('isard: not a COLLADA document');

  // Every element by its id: the document's references are `#id`
  const byId = new Map<string, XmlElement>();
  const index = (e: XmlElement) => {
    if (e.attributes.id) byId.set(e.attributes.id, e);
    e.children.forEach(index);
  };

  index(root);

  const ref = (url: string | undefined) => (url?.startsWith('#') ? byId.get(url.slice(1)) : undefined);
  const asset = child(root, 'asset');
  const metres = Number(child(asset, 'unit')?.attributes.meter ?? 1) || 1;
  const up = (childText(asset, 'up_axis') ?? 'Y_UP').trim();
  // To glTF's axes, in metres
  const axes = (UP_AXES[up] ?? UP_AXES.Y_UP ?? IDENTITY).map((v, i) => (i < 12 ? v * metres : v));

  const materials: Material[] = [];
  const materialIds = new Map<string, number>();
  /** A material's index by its id, read from its effect (once) */
  const materialOf = (id: string | undefined): number => {
    const known = materialIds.get(id ?? '');

    if (known !== undefined) return known;

    const effect = ref(child(ref(id ? `#${id}` : undefined), 'instance_effect')?.attributes.url);
    const profile = child(effect, 'profile_COMMON');
    const technique = child(profile, 'technique');
    const shading = technique?.children.find((c) => ['phong', 'lambert', 'blinn', 'constant'].includes(c.name));
    const diffuse = child(shading, 'diffuse') ?? child(shading, 'emission');
    const [r = 0.8, g = 0.8, b = 0.8, a = 1] = numbers(child(diffuse, 'color'));
    const transparency = Number(childText(child(shading, 'transparency'), 'float') ?? 1);
    // The texture: sampler, surface, image (COLLADA 1.4's chain by the profile's params' sids)
    const param = (sid: string | undefined) =>
      profile?.children.find((p) => p.name === 'newparam' && p.attributes.sid === sid);
    const texture = child(diffuse, 'texture')?.attributes.texture;
    const sampler = child(param(texture), 'sampler2D');
    const surface = child(param(childText(sampler, 'source')?.trim()), 'surface');
    const imageId = (childText(surface, 'init_from') ?? texture ?? '').trim();
    const path = (childText(byId.get(imageId), 'init_from') ?? '').trim();
    const opacity = Math.min(a, Number.isFinite(transparency) ? transparency : 1);
    const material: Material = { color: [r, g, b, opacity], ...(path && images[path] && { image: path }) };
    const at = materials.length;

    materials.push(material);
    materialIds.set(id ?? '', at);

    return at;
  };

  const primitives: Primitive[] = [];

  /** The primitives of a geometry instanced under `matrix`, its materials bound by `binding` */
  const addGeometry = (geometry: XmlElement, matrix: Matrix, binding: Map<string, string>) => {
    const mesh = child(geometry, 'mesh');
    /** A source's values and stride */
    const sourceOf = (url: string | undefined): { values: number[]; stride: number } | undefined => {
      const element = ref(url);

      if (element?.name === 'vertices') {
        return sourceOf(
          children(element, 'input').find((i) => i.attributes.semantic === 'POSITION')?.attributes.source,
        );
      }

      const accessor = child(child(element, 'technique_common'), 'accessor');

      return (
        element && { values: numbers(child(element, 'float_array')), stride: Number(accessor?.attributes.stride ?? 3) }
      );
    };

    mesh?.children.forEach((part) => {
      if (!['triangles', 'polylist', 'polygons'].includes(part.name)) return;

      const inputs = children(part, 'input');
      const stride = inputs.reduce((n, i) => Math.max(n, Number(i.attributes.offset ?? 0) + 1), 1);
      const input = (semantic: string) => inputs.find((i) => i.attributes.semantic === semantic);
      const [vertex, texcoord] = [input('VERTEX'), input('TEXCOORD')];
      const positions = sourceOf(vertex?.attributes.source);
      const uvs = sourceOf(texcoord?.attributes.source);

      if (!vertex || !positions) return;

      // The polygons' corners as index tuples, then each polygon fanned into triangles
      const lists = part.name === 'polygons' ? children(part, 'p').map(numbers) : [numbers(child(part, 'p'))];
      // Each list's polygons' corner counts
      const counts = lists.map((p) => {
        if (part.name === 'triangles') return Array.from({ length: Number(part.attributes.count ?? 0) }, () => 3);

        return part.name === 'polylist' ? numbers(child(part, 'vcount')) : [p.length / stride];
      });
      const out: Primitive = {
        positions: [],
        uvs: [],
        indices: [],
        material: materialOf(binding.get(part.attributes.material ?? '') ?? part.attributes.material),
      };
      const corners = new Map<string, number>();
      const corner = (p: number[], at: number): number => {
        const v = p[at + Number(vertex.attributes.offset ?? 0)] ?? 0;
        const t = texcoord ? (p[at + Number(texcoord.attributes.offset ?? 0)] ?? 0) : -1;
        const key = `${v}/${t}`;
        const known = corners.get(key);

        if (known !== undefined) return known;

        const [x = 0, y = 0, z = 0] = positions.values.slice(v * positions.stride, v * positions.stride + 3);

        out.positions.push(
          (matrix[0] ?? 0) * x + (matrix[4] ?? 0) * y + (matrix[8] ?? 0) * z + (matrix[12] ?? 0),
          (matrix[1] ?? 0) * x + (matrix[5] ?? 0) * y + (matrix[9] ?? 0) * z + (matrix[13] ?? 0),
          (matrix[2] ?? 0) * x + (matrix[6] ?? 0) * y + (matrix[10] ?? 0) * z + (matrix[14] ?? 0),
        );
        if (uvs) {
          // glTF's v runs down the image
          out.uvs.push(uvs.values[t * uvs.stride] ?? 0, 1 - (uvs.values[t * uvs.stride + 1] ?? 0));
        }
        corners.set(key, corners.size);

        return corners.size - 1;
      };

      lists.forEach((p, l) => {
        let at = 0;

        (counts[l] ?? []).forEach((n) => {
          const first = corner(p, at * stride);

          for (let k = 1; k + 1 < n; k += 1) {
            out.indices.push(first, corner(p, (at + k) * stride), corner(p, (at + k + 1) * stride));
          }
          at += n;
        });
      });
      // A mirroring transform turns the faces inside out: wound back
      if (determinant(matrix) < 0) {
        for (let i = 0; i + 2 < out.indices.length; i += 3) {
          [out.indices[i + 1], out.indices[i + 2]] = [out.indices[i + 2] ?? 0, out.indices[i + 1] ?? 0];
        }
      }
      if (out.indices.length > 0) primitives.push(out);
    });
  };

  /** A node and those under it, under `parent`'s transform */
  const addNode = (node: XmlElement, parent: Matrix, depth = 0) => {
    if (depth > 64) return;

    const matrix = multiply(parent, transformOf(node));

    node.children.forEach((c) => {
      if (c.name === 'node') addNode(c, matrix, depth + 1);
      if (c.name === 'instance_node') {
        const target = ref(c.attributes.url);

        if (target) addNode(target, matrix, depth + 1);
      }
      if (c.name === 'instance_geometry') {
        const geometry = ref(c.attributes.url);
        const binding = new Map(
          children(child(child(c, 'bind_material'), 'technique_common'), 'instance_material').map((m) => [
            m.attributes.symbol ?? '',
            (m.attributes.target ?? '').replace(/^#/, ''),
          ]),
        );

        if (geometry) addGeometry(geometry, matrix, binding);
      }
    });
  };

  const scene =
    ref(child(child(root, 'scene'), 'instance_visual_scene')?.attributes.url) ??
    child(child(root, 'library_visual_scenes'), 'visual_scene');

  children(scene, 'node').forEach((node) => {
    addNode(node, axes);
  });
  if (primitives.length === 0) throw new Error('isard: no mesh in the COLLADA document');

  return gltfOf(primitives, materials, images);
};

/** The determinant of a matrix's upper 3×3 */
const determinant = (m: Matrix): number => {
  const [a = 0, b = 0, c = 0, , d = 0, e = 0, f = 0, , g = 0, h = 0, i = 0] = m;

  return a * (e * i - f * h) - d * (b * i - c * h) + g * (b * f - c * e);
};

/** The glTF binary of primitives and their materials: each primitive's positions, texture coordinates and indices,
 * then the images, in its buffer */
const gltfOf = (primitives: Primitive[], materials: Material[], images: ColladaImages): Uint8Array<ArrayBuffer> => {
  const used = [...new Set(materials.flatMap((m) => (m.image ? [m.image] : [])))];
  const parts: Uint8Array[] = [];
  const views: { buffer: 0; byteOffset: number; byteLength: number; target?: number }[] = [];
  let offset = 0;
  /** A part appended to the buffer, 4-byte aligned; its view's index */
  const append = (bytes: Uint8Array, target?: number): number => {
    views.push({ buffer: 0, byteOffset: offset, byteLength: bytes.byteLength, ...(target && { target }) });
    parts.push(bytes);
    offset += Math.ceil(bytes.byteLength / 4) * 4;

    return views.length - 1;
  };
  const accessors: Record<string, unknown>[] = [];
  const meshes = primitives.map((p) => {
    const count = p.positions.length / 3;

    accessors.push({
      bufferView: append(new Uint8Array(new Float32Array(p.positions).buffer), 34962),
      componentType: 5126,
      count,
      type: 'VEC3',
      ...bounds(p.positions),
    });

    const position = accessors.length - 1;
    const textured = p.uvs.length > 0 && materials[p.material]?.image !== undefined;

    if (textured) {
      accessors.push({
        bufferView: append(new Uint8Array(new Float32Array(p.uvs).buffer), 34962),
        componentType: 5126,
        count,
        type: 'VEC2',
      });
    }

    const uv = accessors.length - 1;

    accessors.push({
      bufferView: append(new Uint8Array(new Uint32Array(p.indices).buffer), 34963),
      componentType: 5125,
      count: p.indices.length,
      type: 'SCALAR',
    });

    return {
      attributes: { POSITION: position, ...(textured && { TEXCOORD_0: uv }) },
      indices: accessors.length - 1,
      material: p.material,
    };
  });
  const imageViews = used.map((path) => append(images[path] ?? new Uint8Array()));
  const bin = new Uint8Array(offset);
  let at = 0;

  parts.forEach((p) => {
    bin.set(p, at);
    at += Math.ceil(p.byteLength / 4) * 4;
  });

  const gltf = {
    asset: { version: '2.0', generator: 'isard (COLLADA)' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{ primitives: meshes }],
    materials: materials.map(({ color, image }) => ({
      pbrMetallicRoughness: {
        baseColorFactor: color,
        metallicFactor: 0,
        roughnessFactor: 1,
        ...(image && { baseColorTexture: { index: used.indexOf(image) } }),
      },
      ...(color[3] < 1 && { alphaMode: 'BLEND' }),
      doubleSided: true,
    })),
    ...(used.length > 0 && {
      textures: used.map((_, i) => ({ source: i, sampler: 0 })),
      samplers: [{ magFilter: 9729, minFilter: 9987, wrapS: 10497, wrapT: 10497 }],
      images: used.map((path, i) => ({
        bufferView: imageViews[i],
        mimeType: /\.png$/i.test(path) ? 'image/png' : 'image/jpeg',
      })),
    }),
    accessors,
    bufferViews: views,
    buffers: [{ byteLength: bin.byteLength }],
  };

  return glbOf(gltf, bin);
};

/** A COLLADA file and its textures (next to it) read as a glTF binary for `map.addModels({ data })` */
export const loadCollada = async (url: string, init?: RequestInit): Promise<Uint8Array<ArrayBuffer>> => {
  const response = await fetch(url, init);

  if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);

  const source = await response.text();
  const base = new URL(url, typeof document === 'undefined' ? undefined : document.baseURI);
  const images = Object.fromEntries(
    await Promise.all(
      colladaImages(source).map(async (path) => {
        const image = await fetch(new URL(path, base), init).catch(() => undefined);

        return [path, image?.ok ? new Uint8Array(await image.arrayBuffer()) : new Uint8Array()] as const;
      }),
    ),
  );

  return parseCollada(source, Object.fromEntries(Object.entries(images).filter(([, bytes]) => bytes.byteLength > 0)));
};
