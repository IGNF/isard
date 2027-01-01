/** KLV metadata (MISB ST 0601): packets read alone and from an MPEG-TS stream, timed; the camera of a packet, aimed at
 * its frame's center or by its angles, interpolated at a video's time */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { type KlvFrame, klvCamera, klvCameraAt, parseKlv } from '../../src/generated/imagery/module.ts';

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

/** A BER length */
const ber = (length: number): number[] => (length < 128 ? [length] : [0x82, ...integer(length, 2)]);

/** A UAS Local Set packet of the items given (tag, bytes) */
const packet = (items: [number, number[]][]): number[] => {
  const value = items.flatMap(([tag, bytes]) => [tag, ...ber(bytes.length), ...bytes]);

  return [...KEY, ...ber(value.length), ...value];
};

/** A sensor over (6, 45) at 1000 m, its stamp `seconds` from 0, looking at a frame's center 1 km north at 0 m */
const sensorPacket = (seconds: number, latitude = 45): number[] =>
  packet([
    [2, integer(seconds * 1e6, 8)],
    [5, scaled(0, 2, false, 0, 360)],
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

/** A 188-byte TS packet of `pid` carrying `payload` (padded by an adaptation field) */
const tsPacket = (pid: number, start: boolean, payload: number[]): number[] => {
  const header = [0x47, (start ? 0x40 : 0) | (pid >> 8), pid & 0xff];
  const room = 188 - 4;

  if (payload.length >= room) return [...header, 0x10, ...payload.slice(0, room)];

  const stuffing = room - payload.length - 1;

  return [...header, 0x30, stuffing, ...(stuffing > 0 ? [0, ...Array(stuffing - 1).fill(0xff)] : []), ...payload];
};

/** A PES packet's header, with a PTS (90 kHz) or none */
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
const transportStream = (parts: ({ video: number } | { klv: number[] })[]): Uint8Array => {
  const pat = [0, 0x00, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe0 | 0x10, 0x00, 0, 0, 0, 0];
  const pmt = [
    0, 0x02, 0xb0, 23, 0, 1, 0xc1, 0, 0, 0xe1, 0x00, 0xf0, 0, 0x1b, 0xe1, 0x00, 0xf0, 0, 0x06, 0xe1, 0x01, 0xf0, 0, 0,
    0, 0, 0,
  ];
  const packets = [
    tsPacket(0, true, pat),
    tsPacket(0x1000, true, pmt),
    ...parts.map((part) =>
      'video' in part
        ? tsPacket(0x100, true, [...pes(0xe0, part.video), 0, 0, 0, 1])
        : tsPacket(0x101, true, [...pes(0xbd), ...part.klv]),
    ),
  ];

  return Uint8Array.from(packets.flat());
};

describe('KLV metadata', () => {
  test('packets alone: their values, timed by their stamps from the first', () => {
    const frames = parseKlv(Uint8Array.from([...sensorPacket(10), ...sensorPacket(12.5)]));
    const [first, second] = frames;

    expect(frames).toHaveLength(2);
    expect(first?.time).toBe(0);
    expect(second?.time).toBeCloseTo(2.5);
    expect(first?.sensor.position?.[0]).toBeCloseTo(6, 6);
    expect(first?.sensor.position?.[1]).toBeCloseTo(45, 6);
    expect(first?.sensor.altitude).toBeCloseTo(1000, 0);
    expect(first?.sensor.horizontalFov).toBeCloseTo(30, 2);
    expect(first?.sensor.elevation).toBeCloseTo(-45, 4);
    expect(first?.frameCenter?.altitude).toBeCloseTo(0, 0);
  });

  test("an MPEG-TS stream: each packet at the video's last frame before it, from the video's first", () => {
    const stream = transportStream([
      { video: 900_000 },
      { video: 990_000 },
      { klv: sensorPacket(100) },
      { video: 1_080_000 },
      { klv: sensorPacket(100.2) },
    ]);
    const frames = parseKlv(stream);

    expect(frames.map((f) => f.time)).toEqual([1, 2]);
  });

  test("a packet's camera: above sea level, aimed at its frame's center, at the relief's altitude there", () => {
    const [frame] = parseKlv(Uint8Array.from(sensorPacket(0)));
    const camera = frame && klvCamera(frame);

    expect(camera?.altitudeReference).toBe('sea');
    expect(camera?.height).toBeCloseTo(1000, 0);
    expect(camera?.direction).toBeCloseTo(0, 1);
    // 1000 m down over 1000 m north
    expect(camera?.tilt).toBeCloseTo(-45, 1);
    expect(camera?.fov).toBeCloseTo(30, 2);
    expect(camera?.verticalFov).toBeCloseTo(20, 2);
    // The relief at 500 m there: 500 m down over 1000 m
    expect(frame && klvCamera(frame, () => 500)?.tilt).toBeCloseTo(-26.57, 1);
  });

  test("without a frame's center, its angles: the platform's composed with the sensor's", () => {
    const frame: KlvFrame = {
      time: 0,
      platform: { heading: 90, pitch: 0, roll: 0 },
      sensor: { position: [6, 45], altitude: 1000, horizontalFov: 10, azimuth: 90, elevation: -30, roll: 0 },
    };
    const camera = klvCamera(frame);

    // Heading east, the sensor turned right: south, 30° down
    expect(camera?.direction).toBeCloseTo(180, 6);
    expect(camera?.tilt).toBeCloseTo(-30, 6);
    expect(camera?.roll).toBeCloseTo(0, 6);
    // The platform rolled right 10°: the sensor looking ahead rolled with it
    const rolled = klvCamera({
      ...frame,
      platform: { heading: 0, pitch: 0, roll: 10 },
      sensor: { ...frame.sensor, azimuth: 0, elevation: 0 },
    });

    expect(rolled?.roll).toBeCloseTo(10, 6);
  });

  test("the camera at a video's time: between the two packets round it, before and after theirs", () => {
    const frames = [0, 10].map(
      (time, i): KlvFrame => ({
        time,
        platform: { heading: i === 0 ? 350 : 10 },
        sensor: { position: [6 + i * 0.01, 45], altitude: 1000 + i * 100, horizontalFov: 20 },
      }),
    );

    expect(klvCameraAt(frames, 5)?.position[0]).toBeCloseTo(6.005);
    expect(klvCameraAt(frames, 5)?.height).toBeCloseTo(1050);
    // The shortest turn, across north
    expect(klvCameraAt(frames, 5)?.direction).toBeCloseTo(0, 6);
    expect(klvCameraAt(frames, -1)?.height).toBeCloseTo(1000);
    expect(klvCameraAt(frames, 20)?.height).toBeCloseTo(1100);
    expect(klvCameraAt([], 1)).toBeUndefined();
  });
});

describe('KLV metadata against tests/fixtures/klv.json (read by isard-layers too)', () => {
  const fixture = JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures/klv.json'), 'utf8'));
  const bytes = (hex: string) => Uint8Array.from(hex.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
  /** Every number of `read` within the fixture's tolerance of `expected`'s, the same keys present */
  const near = (read: unknown, expected: unknown, path: string): void => {
    if (typeof expected === 'number') {
      expect(typeof read, path).toBe('number');
      expect(Math.abs((read as number) - expected), path).toBeLessThanOrEqual(
        fixture.tolerance * Math.max(1, Math.abs(expected)),
      );
    } else if (expected && typeof expected === 'object') {
      const keys = (value: object) =>
        Object.keys(value).filter((k) => (value as Record<string, unknown>)[k] !== undefined);

      expect(keys(read as object).sort(), path).toEqual(keys(expected).sort());
      Object.entries(expected).forEach(([k, v]) => {
        near((read as Record<string, unknown>)[k], v, `${path}.${k}`);
      });
    } else expect(read ?? null, path).toEqual(expected as object | null);
  };

  test("MISB ST 0601.8's example Local Set: the values the standard gives", () => {
    const [frame] = parseKlv(bytes(fixture.misb.packet));

    expect(frame?.timestamp).toBe(fixture.misb.items[0].value);
    expect(frame?.platform.heading).toBeCloseTo(159.974365, 5);
    expect(frame?.sensor.position?.[1]).toBeCloseTo(60.17682297, 7);
    expect(frame?.frameCenter?.position[0]).toBeCloseTo(29.15789012, 7);
  });

  test('packets alone and from an MPEG-TS stream, their cameras, the cameras at times', () => {
    fixture.streams.forEach((stream: Record<string, unknown> & { name: string; bytes: string }) => {
      const frames = parseKlv(bytes(stream.bytes));

      near(frames, stream.frames, stream.name);
      near(
        frames.map((f) => klvCamera(f) ?? null),
        stream.cameras,
        `${stream.name} cameras`,
      );
      near(
        frames.map((f) => klvCamera(f, () => 500) ?? null),
        stream.camerasOnRelief,
        `${stream.name} on the relief`,
      );
      (stream.camerasAt as { time: number; camera: unknown }[]).forEach(({ time, camera }) => {
        near(klvCameraAt(frames, time) ?? null, camera, `${stream.name} at ${time}`);
      });
    });
  });

  test('what the page throws as it gives the relief is thrown, not taken for no relief', () => {
    const [frame] = fixture.streams.flatMap((stream: { bytes: string }) =>
      parseKlv(bytes(stream.bytes)).filter((f) => f.frameCenter),
    );
    const failing = () => {
      throw new Error('no relief yet');
    };

    expect(() => klvCamera(frame, failing)).toThrow('no relief yet');
    expect(() => klvCameraAt([frame], 0, failing)).toThrow('no relief yet');
  });
});
