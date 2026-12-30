/**
 * Writes tests/fixtures/klv.json and tests/fixtures/panoramas.json, read by the SDK's tests
 * (packages/typescript/test/imagery/) and by isard-layers' (crates/domain/layers/tests/imagery_*.rs): what the SDK's
 * TypeScript read and computed before its port to Rust, a characterization. The KLV fixture also holds MISB ST 0601.8's
 * example Local Set with the values the standard gives for it, an external reference. It runs the TypeScript of the
 * checkout it is given: one of main before the port (`imagery/klv.ts` and `cameraNumbers` still in TypeScript, e.g.
 * `git worktree add <dir> 3f5ecb0ed`, then `bun run build` there):
 *
 *   bun scripts/test/imagery-fixture.ts <a checkout before the port, built>
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const before = process.argv[2];

if (!before) throw new Error('imagery-fixture: give a checkout before the port (see above)');
const src = join(before, 'packages/typescript/src');

const { klvCamera, klvCameraAt, parseKlv } = await import(join(src, 'imagery/klv.ts'));
const { cameraNumbers } = await import(join(src, 'imagery/video.ts'));
const { loadPanoramas, photoCamera } = await import(join(src, 'imagery/panoramas.ts'));
// Where that older checkout has it
const { getCrs, gridNorth } = await import(join(src, 'geodesy/geodesy.api.ts'));

// KLV ----------------------------------------------------------------------------------------------------------------

const KEY = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x0b, 0x01, 0x01, 0x0e, 0x01, 0x03, 0x01, 0x01, 0x00, 0x00, 0x00];

/** `value` in `bytes` bytes, big-endian (two's complement below 0) */
const integer = (value: number, bytes: number): number[] => {
  const full = 2 ** (8 * bytes);
  const raw = value < 0 ? full + value : value;

  return Array.from({ length: bytes }, (_, i) => Math.floor(raw / 2 ** (8 * (bytes - 1 - i))) % 256);
};

/** A value mapped onto its integer range, as ST 0601 encodes it */
const scaled = (value: number, bytes: number, signed: boolean, min: number, max: number): number[] => {
  const full = 2 ** (8 * bytes);

  return integer(
    Math.round(signed ? (value * (full - 2)) / (max - min) : ((value - min) * (full - 1)) / (max - min)),
    bytes,
  );
};

const ber = (length: number): number[] => (length < 128 ? [length] : [0x82, ...integer(length, 2)]);

/** ST 0601's checksum: the 16-bit sum of the packet's bytes up to the checksum's value, each other byte shifted */
const checksum = (bytes: number[]): number[] =>
  integer(
    bytes.reduce((sum, byte, i) => (sum + (i % 2 === 0 ? byte << 8 : byte)) & 0xffff, 0),
    2,
  );

/** A UAS Local Set packet of the items given (tag, bytes), its checksum last */
const packet = (items: [number, number[]][]): number[] => {
  const body = items.flatMap(([tag, bytes]) => [tag, ...ber(bytes.length), ...bytes]);
  const head = [...KEY, ...ber(body.length + 4), ...body, 1, 2];

  return [...head, ...checksum(head)];
};

/** MISB ST 0601.8's example Local Set: each item's bytes as the standard prints them, and the value it gives. The
 * two signed 16-bit items (platform pitch and roll) take the standard's mapping, over 2¹⁶ − 2 (-0.4315317, 3.4058657),
 * as klvdata reads them: the example table prints them over 2¹⁶ − 1 (-0.4315251, 3.405814) */
const MISB: [tag: number, hex: string, name: string, value: number][] = [
  [2, '000459F4A6AA4AA8', 'timestamp', 1_224_807_209_913_000],
  [5, '71C2', 'platform.heading', 159.974_365_224_689],
  [6, 'FD3D', 'platform.pitch', (-707 * 40) / 65_534],
  [7, '08B8', 'platform.roll', (2232 * 100) / 65_534],
  [13, '5595B66D', 'sensor.latitude', 60.176_822_966_978],
  [14, '5B5360C4', 'sensor.longitude', 128.426_759_042_045],
  [15, 'C221', 'sensor.altitude', 14_190.719_462_882_4],
  [16, 'CD9C', 'sensor.horizontalFov', 144.571_298_088_045],
  [17, 'D917', 'sensor.verticalFov', 152.643_626_916_918],
  [18, '724A0A20', 'sensor.azimuth', 160.719_211_474_396],
  [19, '87F84B86', 'sensor.elevation', -168.792_324_833_941],
  [20, '00000000', 'sensor.roll', 0],
  [21, '03830926', 'sensor.slantRange', 68_590.983_298_744_2],
  [23, 'F101A229', 'frameCenter.latitude', -10.542_388_633_146_3],
  [24, '14BC082B', 'frameCenter.longitude', 29.157_890_122_923_6],
  [25, '34F3', 'frameCenter.altitude', 3216.037_198_443_58],
];

const hexBytes = (hex: string): number[] => (hex.match(/../g) ?? []).map((pair) => Number.parseInt(pair, 16));
const hexOf = (bytes: ArrayLike<number>): string => Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');

/** A sensor over (6, `latitude`) at 1000 m, its stamp `seconds` from 0, looking at a frame's center 1 km north at 0 m
 * (the SDK's tests' packet) */
const sensorPacket = (seconds: number, latitude = 45, heading = 0): number[] =>
  packet([
    [2, integer(seconds * 1e6, 8)],
    [5, scaled(heading, 2, false, 0, 360)],
    [13, scaled(latitude, 4, true, -90, 90)],
    [14, scaled(6, 4, true, -180, 180)],
    [15, scaled(1000, 2, false, -900, 19_000)],
    [16, scaled(30, 2, false, 0, 180)],
    [17, scaled(20, 2, false, 0, 180)],
    [19, scaled(-45, 4, true, -180, 180)],
    [23, scaled(latitude + 1000 / 111_195, 4, true, -90, 90)],
    [24, scaled(6, 4, true, -180, 180)],
    [25, scaled(0, 2, false, -900, 19_000)],
  ]);

/** A sensor without a frame's center: its camera from its angles alone (heading, pitch, roll, azimuth, elevation,
 * roll) */
const anglesPacket = (seconds: number, angles: number[]): number[] =>
  packet([
    [2, integer(seconds * 1e6, 8)],
    [5, scaled(angles[0] ?? 0, 2, false, 0, 360)],
    [6, scaled(angles[1] ?? 0, 2, true, -20, 20)],
    [7, scaled(angles[2] ?? 0, 2, true, -50, 50)],
    [13, scaled(48.85, 4, true, -90, 90)],
    [14, scaled(2.35, 4, true, -180, 180)],
    [15, scaled(2500, 2, false, -900, 19_000)],
    [16, scaled(12, 2, false, 0, 180)],
    [18, scaled(angles[3] ?? 0, 4, false, 0, 360)],
    [19, scaled(angles[4] ?? 0, 4, true, -180, 180)],
    [20, scaled(angles[5] ?? 0, 4, false, 0, 360)],
    [21, scaled(4200, 4, false, 0, 5_000_000)],
  ]);

const tsPacket = (pid: number, start: boolean, payload: number[]): number[] => {
  const header = [0x47, (start ? 0x40 : 0) | (pid >> 8), pid & 0xff];
  const room = 188 - 4;

  if (payload.length >= room) return [...header, 0x10, ...payload.slice(0, room)];

  const stuffing = room - payload.length - 1;

  return [...header, 0x30, stuffing, ...(stuffing > 0 ? [0, ...Array(stuffing - 1).fill(0xff)] : []), ...payload];
};

const pes = (streamId: number, pts?: number): number[] => {
  if (pts === undefined) return [0, 0, 1, streamId, 0, 0, 0x84, 0x00, 0x00];

  const p = [
    0x21 | (Math.floor(pts / 2 ** 30) << 1),
    Math.floor(pts / 2 ** 22) % 256,
    ((Math.floor(pts / 2 ** 15) % 128) << 1) | 1,
    Math.floor(pts / 2 ** 7) % 256,
    ((pts % 128) << 1) | 1,
  ];

  return [0, 0, 1, streamId, 0, 0, 0x84, 0x80, 5, ...p];
};

/** A stream: its PAT, its PMT (video on 0x100, KLV on 0x101), then video frames and KLV packets as given */
const transportStream = (parts: ({ video: number } | { klv: number[] })[]): number[] => {
  const pat = [0, 0x00, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe0 | 0x10, 0x00, 0, 0, 0, 0];
  const pmt = [
    0, 0x02, 0xb0, 23, 0, 1, 0xc1, 0, 0, 0xe1, 0x00, 0xf0, 0, 0x1b, 0xe1, 0x00, 0xf0, 0, 0x06, 0xe1, 0x01, 0xf0, 0, 0,
    0, 0, 0,
  ];

  return [
    tsPacket(0, true, pat),
    tsPacket(0x1000, true, pmt),
    ...parts.map((part) =>
      'video' in part
        ? tsPacket(0x100, true, [...pes(0xe0, part.video), 0, 0, 0, 1])
        : tsPacket(0x101, true, [...pes(0xbd), ...part.klv]),
    ),
  ].flat();
};

/** Numbers as JSON keeps them: undefined left out */
const plain = (value: unknown): unknown => JSON.parse(JSON.stringify(value));

const misbPacket = packet(MISB.map(([tag, hex]) => [tag, hexBytes(hex)]));
const [misbFrame] = parseKlv(Uint8Array.from(misbPacket));
const valueAt = (frame: Record<string, unknown>, path: string): number => {
  const [head, tail] = path.split('.');
  const at = (record: unknown, key: string) => (record as Record<string, unknown>)[key];

  if (head === 'timestamp') return frame.timestamp as number;
  if (tail === 'latitude' || tail === 'longitude') {
    const position = head === 'sensor' ? at(frame.sensor, 'position') : at(frame.frameCenter, 'position');

    return (position as number[])[tail === 'latitude' ? 1 : 0] ?? Number.NaN;
  }

  return at(frame[head ?? ''], tail ?? '') as number;
};

// The standard's values, as read by the TypeScript: the fixture's tolerance holds them
MISB.forEach(([, , name, value]) => {
  const read = valueAt(misbFrame, name);

  if (!(Math.abs(read - value) <= 1e-6 * Math.max(1, Math.abs(value))))
    throw new Error(`MISB ST 0601.8 example: ${name} read ${read}, the standard gives ${value}`);
});

const streams = {
  packets: [...sensorPacket(10), ...sensorPacket(12.5, 45.01, 20)],
  angles: [
    ...anglesPacket(0, [30, 2, -3, 15, -60, 0]),
    ...anglesPacket(1, [40, -5, 10, 350, -90, 0]),
    ...anglesPacket(2, [350, 0, 0, 20, -20, 5]),
  ],
  transportStream: transportStream([
    { video: 900_000 },
    { video: 990_000 },
    { klv: sensorPacket(100) },
    { video: 1_080_000 },
    { klv: sensorPacket(100.2, 45.002) },
  ]),
};

const klv = {
  about:
    'KLV metadata (MISB ST 0601): MISB ST 0601.8 example Local Set (each item as the standard prints it, the value it gives, `tolerance` relative; the platform pitch and roll by the mapping of the standard over 2^16 - 2, its example table printing them over 2^16 - 1); then packets alone, packets from an MPEG-TS stream, as the SDK TypeScript read them (`frames`), their cameras (`klvCamera`, without relief and with the relief at 500 m) and the cameras at times (`klvCameraAt`). Written by scripts/test/imagery-fixture.ts',
  tolerance: 1e-6,
  misb: {
    packet: hexOf(misbPacket),
    items: MISB.map(([tag, hex, name, value]) => ({ tag, hex, name, value })),
  },
  streams: Object.entries(streams).map(([name, bytes]) => {
    const frames = parseKlv(Uint8Array.from(bytes));
    const last = frames.at(-1)?.time ?? 0;
    const times = [-1, 0, last / 3, last / 2, last, last + 1];

    return {
      name,
      bytes: hexOf(bytes),
      frames: plain(frames),
      cameras: plain(frames.map((frame: unknown) => klvCamera(frame) ?? null)),
      camerasOnRelief: plain(frames.map((frame: unknown) => klvCamera(frame, () => 500) ?? null)),
      camerasAt: plain(times.map((time) => ({ time, camera: klvCameraAt(frames, time) ?? null }))),
    };
  }),
};

// Panoramas -----------------------------------------------------------------------------------------------------------

/** Calibrations as iTowns' immersive examples give them: a pinhole with MicMac's distortion, one without */
const calibrations = [
  {
    id: 300,
    rotation: [0, -1, 0, 0, 0, -1, 1, 0, 0],
    position: [0.1, 0.2, 2.3],
    projection: [1150.66, 0, 1009.34, 0, 1150.66, 1025.37, 0, 0, 1],
    size: [2048, 2048],
    distortion: { pps: [1042.18, 1020.33], poly357: [-1.1e-7, 3.2e-14, -2.5e-21], limit: 1450 },
  },
  {
    id: 301,
    rotation: [0.5, -0.866, 0, 0, 0, -1, 0.866, 0.5, 0],
    position: [0, -0.2, 2.25],
    projection: [1149.8, 0.3, 1013.2, 0, 1149.9, 1019.7, 0, 0, 1],
    size: [2048, 2048],
  },
];
/** Panoramas in Lambert-93: Paris, Brest (#508: the convergence there some 5.4°) */
const orientations = {
  crs: { properties: { name: 'EPSG:2154' } },
  features: [
    {
      geometry: { coordinates: [651_500, 6_861_000, 35.2] },
      properties: { id: 'p1', heading: 12.5, pitch: 1.2, roll: -0.7 },
    },
    {
      geometry: { coordinates: [145_000, 6_836_000, 20.1] },
      properties: { id: 'p2', heading: 250, pitch: -0.4, roll: 2.1 },
    },
    { geometry: { coordinates: [1_050_000, 6_840_000, 140] }, properties: { id: 3, heading: 0, pitch: 0, roll: 0 } },
  ],
};

const realFetch = globalThis.fetch;

globalThis.fetch = (async (url: string) =>
  url === 'orientations' ? Response.json(orientations) : Response.json(calibrations)) as unknown as typeof fetch;

const shown: unknown[] = [];
const host = {
  setPanorama: (
    lon: number,
    lat: number,
    height: number,
    rotation: Float64Array,
    cameras: Float64Array,
    radius: number,
    opacity: number,
  ) => shown.push({ lon, lat, height, rotation: [...rotation], cameras: [...cameras], radius, opacity }),
  setPanoramaImage: () => undefined,
  clearPanorama: () => undefined,
  geoidHeight: () => 44.5,
  firstPerson: () => undefined,
  setFirstPerson: () => undefined,
  elevationAt: () => 30,
  listen: () => () => undefined,
};
const panoramas = await loadPanoramas(host, {
  url: 'images/{panoId}-{cameraId}.jpg',
  orientationsUrl: 'orientations',
  calibrationUrl: 'calibrations',
  backgroundDistance: 800,
  opacity: 0.8,
});

for (const pano of panoramas.list) await panoramas.show(pano.index).catch(() => undefined);

globalThis.fetch = realFetch;

const lambert93 = getCrs('EPSG:2154');
const panoramasFixture = {
  about:
    "Street-level panoramas as the SDK TypeScript read and placed them before their port: calibrated (Lambert-93 orientations, iTowns calibrations, the geoid's height 44.5 m) → each panorama's place, heading (the file's: #508), grid north, and what `setPanorama` took (position, rotation to east-north-up row-major, the cameras' 25 numbers each); a 360° photo's camera numbers (`photoCamera`); a projector's numbers (`cameraNumbers`). Written by scripts/test/imagery-fixture.ts",
  tolerance: 1e-9,
  calibrated: {
    orientations,
    calibrations,
    geoidHeight: 44.5,
    backgroundDistance: 800,
    opacity: 0.8,
    panoramas: panoramas.list.map((pano: { lonLat: [number, number] }, i: number) => ({
      ...(plain(pano) as object),
      // The file's heading, in the grid: what the SDK gave before #508 turned it to true north
      heading: orientations.features[i]?.properties.heading,
      gridNorth: gridNorth(lambert93, pano.lonLat),
      shown: shown[i],
    })),
  },
  photoCameras: [0, 37.5, 180, 301].map((heading) => ({ heading, numbers: photoCamera(heading) })),
  projectors: [
    { camera: { position: [2.35, 48.85] }, width: 0, height: 0 },
    {
      camera: {
        position: [6.1, 45.2],
        height: 1200,
        altitudeReference: 'sea',
        range: 4000,
        direction: 135,
        tilt: -40,
        roll: 3,
        fov: 25,
      },
      width: 1920,
      height: 1080,
    },
    {
      camera: { position: [-4.48, 48.39], height: 15, direction: 270, tilt: 5, fov: 70, verticalFov: 30 },
      width: 640,
      height: 480,
    },
  ].map((p) => ({ ...p, numbers: [...cameraNumbers(p.camera, p.width, p.height)] })),
};

writeFileSync(join(root, 'tests/fixtures/klv.json'), `${JSON.stringify(klv, null, 2)}\n`);
writeFileSync(join(root, 'tests/fixtures/panoramas.json'), `${JSON.stringify(panoramasFixture, null, 2)}\n`);
console.log('wrote tests/fixtures/klv.json, tests/fixtures/panoramas.json (format them: bunx biome format --write)');
