/** KLV metadata of drone and aircraft videos (MISB ST 0601, the UAS Datalink Local Set): its packets read from an
 * MPEG-TS stream (the metadata's elementary stream, timed by its PES time stamps) or from a stream of packets alone
 * (timed by their Precision Time Stamp), each the platform's attitude, the sensor's place, angles and fields of view;
 * the camera a frame was taken from, as a projector throws it (`ProjectorCamera`). */

import type { ProjectorCamera } from '../map/video.ts';
import type { LonLat } from '../types.ts';

/** One packet of a video's metadata: when, the platform and its sensor (degrees and metres; missing where the packet
 * does not say) */
export interface KlvFrame {
  /** Seconds from the video's start (its first frame's time stamp), or from the first packet's without the video's */
  time: number;
  /** Microseconds since 1970 (the Precision Time Stamp), where given */
  timestamp?: number;
  /** The platform's heading (degrees clockwise from north), pitch (above the horizon) and roll (right wing down) */
  platform: { heading?: number | undefined; pitch?: number | undefined; roll?: number | undefined };
  /** Where the sensor is (its altitude above sea level, metres), where it looks relative to the platform (azimuth
   * clockwise, elevation above the platform's plane, roll), its fields of view across and up, its slant range to the
   * frame's center (metres) */
  sensor: {
    position?: LonLat;
    altitude?: number | undefined;
    azimuth?: number | undefined;
    elevation?: number | undefined;
    roll?: number | undefined;
    horizontalFov?: number | undefined;
    verticalFov?: number | undefined;
    slantRange?: number | undefined;
  };
  /** The point at the middle of the frame, on the ground: where, its altitude above sea level */
  frameCenter?: { position: LonLat; altitude?: number | undefined };
}

/** The UAS Datalink Local Set's Universal Label */
const UAS_LS = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x0b, 0x01, 0x01, 0x0e, 0x01, 0x03, 0x01, 0x01, 0x00, 0x00, 0x00];
const TS_PACKET = 188;
const SYNC = 0x47;
/** The PES clock: 90 kHz */
const PES_HZ = 90_000;

/** An integer's value scaled to its range (ST 0601's mapping): `bits` wide, signed or not, its range `min`..`max`; the
 * signed ones' smallest value (an error) undefined */
const mapped = (bytes: Uint8Array, signed: boolean, min: number, max: number): number | undefined => {
  if (bytes.length === 0 || bytes.length > 6) return undefined;

  const raw = bytes.reduce((value, byte) => value * 256 + byte, 0);
  const full = 2 ** (8 * bytes.length);

  if (!signed) return min + (raw * (max - min)) / (full - 1);

  const value = raw >= full / 2 ? raw - full : raw;

  if (value === -full / 2) return undefined;

  return (value * (max - min)) / (full - 2);
};

const unsigned = (bytes: Uint8Array) => bytes.reduce((value, byte) => value * 256 + byte, 0);

/** A BER length at `at`: the length and where the value starts */
const berLength = (data: Uint8Array, at: number): [length: number, start: number] => {
  const first = data[at] ?? 0;

  if (first < 0x80) return [first, at + 1];

  const count = first & 0x7f;

  return [unsigned(data.subarray(at + 1, at + 1 + count)), at + 1 + count];
};

/** A BER-OID tag at `at`: the tag and where its length starts */
const berTag = (data: Uint8Array, at: number): [tag: number, next: number] => {
  let tag = 0;
  let i = at;

  for (; i < data.length; i += 1) {
    const byte = data[i] ?? 0;

    tag = tag * 128 + (byte & 0x7f);
    if (byte < 0x80) break;
  }

  return [tag, i + 1];
};

/** A Local Set's items, by tag */
const items = (set: Uint8Array): Map<number, Uint8Array> => {
  const found = new Map<number, Uint8Array>();
  let at = 0;

  while (at < set.length) {
    const [tag, lengthAt] = berTag(set, at);
    const [length, start] = berLength(set, lengthAt);

    found.set(tag, set.subarray(start, start + length));
    at = start + length;
  }

  return found;
};

/** A packet's values (`time` set by its caller) */
const frameOf = (set: Map<number, Uint8Array>): Omit<KlvFrame, 'time'> => {
  const value = (tag: number, signed: boolean, min: number, max: number) => {
    const bytes = set.get(tag);

    return bytes ? mapped(bytes, signed, min, max) : undefined;
  };
  const stamp = set.get(2);
  const latitude = value(13, true, -90, 90);
  const longitude = value(14, true, -180, 180);
  const centerLatitude = value(23, true, -90, 90);
  const centerLongitude = value(24, true, -180, 180);

  return {
    ...(stamp ? { timestamp: unsigned(stamp) } : {}),
    platform: {
      heading: value(5, false, 0, 360),
      // The full ranges (tags 90, 91) where given, else the short ones
      pitch: value(90, true, -90, 90) ?? value(6, true, -20, 20),
      roll: value(91, true, -90, 90) ?? value(7, true, -50, 50),
    },
    sensor: {
      ...(latitude !== undefined && longitude !== undefined ? { position: [longitude, latitude] as LonLat } : {}),
      altitude: value(15, false, -900, 19_000),
      azimuth: value(18, false, 0, 360),
      elevation: value(19, true, -180, 180),
      roll: value(20, false, 0, 360),
      horizontalFov: value(16, false, 0, 180),
      verticalFov: value(17, false, 0, 180),
      slantRange: value(21, false, 0, 5_000_000),
    },
    ...(centerLatitude !== undefined && centerLongitude !== undefined
      ? { frameCenter: { position: [centerLongitude, centerLatitude], altitude: value(25, false, -900, 19_000) } }
      : {}),
  };
};

/** Where the UAS Local Set's key starts in `data` from `from`, -1 if nowhere */
const keyAt = (data: Uint8Array, from: number): number => {
  for (let i = data.indexOf(UAS_LS[0] ?? 0, from); i >= 0 && i + UAS_LS.length <= data.length; ) {
    if (UAS_LS.every((byte, k) => data[i + k] === byte)) return i;
    i = data.indexOf(UAS_LS[0] ?? 0, i + 1);
  }

  return -1;
};

/** The UAS Local Sets in `data` (packets one after another, or within other bytes) */
const localSets = (data: Uint8Array): Uint8Array[] => {
  const sets: Uint8Array[] = [];

  for (let at = keyAt(data, 0); at >= 0; ) {
    const [length, start] = berLength(data, at + UAS_LS.length);

    if (start + length > data.length) break;
    sets.push(data.subarray(start, start + length));
    at = keyAt(data, start + length);
  }

  return sets;
};

/** A PES packet's time stamp (its PTS, 90 kHz), if it has one */
const pesTime = (pes: Uint8Array): number | undefined => {
  if (pes[0] !== 0 || pes[1] !== 0 || pes[2] !== 1 || ((pes[7] ?? 0) & 0x80) === 0) return undefined;

  const p = pes.subarray(9, 14);

  return (
    ((p[0] ?? 0) & 0x0e) * 2 ** 29 +
    (p[1] ?? 0) * 2 ** 22 +
    ((p[2] ?? 0) >> 1) * 2 ** 15 +
    (p[3] ?? 0) * 2 ** 7 +
    ((p[4] ?? 0) >> 1)
  );
};

/** A PES packet's payload, past its header */
const pesPayload = (pes: Uint8Array): Uint8Array =>
  pes[0] === 0 && pes[1] === 0 && pes[2] === 1 ? pes.subarray(9 + (pes[8] ?? 0)) : pes;

/** Whether `data` is an MPEG-TS stream: its sync byte every 188 bytes */
const isTransportStream = (data: Uint8Array): boolean =>
  data.length >= 3 * TS_PACKET && [0, 1, 2].every((k) => data[k * TS_PACKET] === SYNC);

/** Video stream types of a PMT: MPEG-1 and 2, MPEG-4 part 2, H.264, H.265 */
const VIDEO_TYPES = new Set([0x01, 0x02, 0x10, 0x1b, 0x24]);

/** A section's (PAT, PMT) bytes past its pointer, and where its entries end (its CRC left out) */
const section = (payload: Uint8Array): [bytes: Uint8Array, end: number] => {
  const bytes = payload.subarray(1 + (payload[0] ?? 0));

  return [bytes, Math.min(3 + ((((bytes[1] ?? 0) & 0x0f) << 8) | (bytes[2] ?? 0)) - 4, bytes.length)];
};

/** A PES packet of the metadata: its bytes, its own time stamp, the video's last before it */
interface MetadataPes {
  chunks: Uint8Array[];
  pts: number | undefined;
  videoPts: number | undefined;
}

/** The PES packets of an MPEG-TS stream's other streams than the video (whole, header included), and the video's
 * first time stamp; the video's own bytes skipped, its time stamps alone read */
const metadataStreams = (data: Uint8Array): { packets: MetadataPes[]; videoStart: number | undefined } => {
  const open = new Map<number, MetadataPes>();
  const packets: MetadataPes[] = [];
  const pmts = new Set<number>();
  const video = new Set<number>();
  let videoStart: number | undefined;
  let videoPts: number | undefined;

  for (let at = 0; at + TS_PACKET <= data.length; at += TS_PACKET) {
    if (data[at] !== SYNC) continue;

    const packet = data.subarray(at, at + TS_PACKET);
    const start = ((packet[1] ?? 0) & 0x40) !== 0;
    const pid = (((packet[1] ?? 0) & 0x1f) << 8) | (packet[2] ?? 0);
    const adaptation = ((packet[3] ?? 0) >> 4) & 0x3;

    if ((adaptation & 1) === 0) continue;

    const payload = packet.subarray(adaptation === 3 ? 5 + (packet[4] ?? 0) : 4);

    if (pid === 0 && start) {
      // The PAT: each program's PMT
      const [bytes, end] = section(payload);

      for (let i = 8; i + 4 <= end; i += 4) {
        if (((bytes[i] ?? 0) << 8) + (bytes[i + 1] ?? 0) !== 0) {
          pmts.add((((bytes[i + 2] ?? 0) & 0x1f) << 8) | (bytes[i + 3] ?? 0));
        }
      }
    } else if (pmts.has(pid) && start) {
      // A PMT: its video streams
      const [bytes, end] = section(payload);
      const info = (((bytes[10] ?? 0) & 0x0f) << 8) | (bytes[11] ?? 0);

      for (let i = 12 + info; i + 5 <= end; i += 5 + ((((bytes[i + 3] ?? 0) & 0x0f) << 8) | (bytes[i + 4] ?? 0))) {
        if (VIDEO_TYPES.has(bytes[i] ?? 0)) video.add((((bytes[i + 1] ?? 0) & 0x1f) << 8) | (bytes[i + 2] ?? 0));
      }
    } else if (video.has(pid)) {
      const pts = start ? pesTime(payload) : undefined;

      if (pts !== undefined) {
        videoStart ??= pts;
        videoPts = pts;
      }
    } else if (pid !== 0x1fff && !pmts.has(pid) && pid !== 0) {
      if (start) {
        const pes = { chunks: [], pts: undefined, videoPts };

        open.set(pid, pes);
        packets.push(pes);
      }
      open.get(pid)?.chunks.push(payload);
    }
  }

  // Each packet whole, its own time stamp read
  packets.forEach((pes) => {
    const whole = new Uint8Array(pes.chunks.reduce((sum, c) => sum + c.length, 0));

    pes.chunks.reduce((offset, c) => {
      whole.set(c, offset);

      return offset + c.length;
    }, 0);
    pes.chunks = [whole];
    pes.pts = pesTime(whole);
  });

  return { packets, videoStart };
};

/** The packets of an MPEG-TS stream, timed from the video's first frame: by their own PES time stamp (synchronous
 * metadata), else by the video's last before them in the stream (asynchronous, as players show them), else by their
 * Precision Time Stamp from the first */
const fromTransportStream = (data: Uint8Array): KlvFrame[] => {
  const { packets, videoStart } = metadataStreams(data);
  const timed = packets.flatMap(({ chunks, pts, videoPts }) =>
    chunks.flatMap((whole) =>
      localSets(pesPayload(whole)).map((set) => ({ pts: pts ?? videoPts, frame: frameOf(items(set)) })),
    ),
  );
  const firstStamp = timed.find((t) => t.frame.timestamp !== undefined)?.frame.timestamp;
  const firstPts = videoStart ?? timed.find((t) => t.pts !== undefined)?.pts;

  return timed
    .map(({ pts, frame }) => ({
      ...frame,
      time:
        pts !== undefined && firstPts !== undefined
          ? (pts - firstPts) / PES_HZ
          : ((frame.timestamp ?? 0) - (firstStamp ?? 0)) / 1e6,
    }))
    .sort((a, b) => a.time - b.time);
};

/** The packets of a stream of KLV packets alone, timed by their Precision Time Stamp from the first */
const fromPackets = (data: Uint8Array): KlvFrame[] => {
  const frames = localSets(data).map((set) => frameOf(items(set)));
  const first = frames.find((f) => f.timestamp !== undefined)?.timestamp ?? 0;

  return frames.map((frame) => ({ ...frame, time: ((frame.timestamp ?? first) - first) / 1e6 }));
};

/** The KLV packets (MISB ST 0601) of a video's metadata: an MPEG-TS stream (the video's own file, its metadata's
 * elementary stream read, timed from its first video frame) or a stream of packets alone (timed by their Precision
 * Time Stamp from the first); in the order of their times */
export const parseKlv = (data: ArrayBuffer | Uint8Array): KlvFrame[] => {
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);

  return isTransportStream(bytes) ? fromTransportStream(bytes) : fromPackets(bytes);
};

const RAD = Math.PI / 180;

type Vec = [number, number, number];

/** A rotation about z (yaw), then y (pitch), then x (roll), in north-east-down axes */
const rotation = (yaw: number, pitch: number, roll: number): Vec[] => {
  const [cy, sy] = [Math.cos(yaw * RAD), Math.sin(yaw * RAD)];
  const [cp, sp] = [Math.cos(pitch * RAD), Math.sin(pitch * RAD)];
  const [cr, sr] = [Math.cos(roll * RAD), Math.sin(roll * RAD)];

  return [
    [cy * cp, cy * sp * sr - sy * cr, cy * sp * cr + sy * sr],
    [sy * cp, sy * sp * sr + cy * cr, sy * sp * cr - cy * sr],
    [-sp, cp * sr, cp * cr],
  ];
};

const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** Column `j` of a rotation: where its axis `j` points */
const column = (m: Vec[], j: number): Vec => [m[0]?.[j] ?? 0, m[1]?.[j] ?? 0, m[2]?.[j] ?? 0];

const multiply = (a: Vec[], b: Vec[]): Vec[] => {
  const columns = [column(b, 0), column(b, 1), column(b, 2)];

  return a.map(
    (row): Vec => [
      dot(row, columns[0] ?? [0, 0, 0]),
      dot(row, columns[1] ?? [0, 0, 0]),
      dot(row, columns[2] ?? [0, 0, 0]),
    ],
  );
};

const cross = (a: Vec, b: Vec): Vec => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];

/** Metres along the ground from `a` to `b` (degrees), east and north: a flat approximation, near enough within the
 * tens of kilometres a sensor sees */
const offset = (a: LonLat, b: LonLat): [east: number, north: number] => {
  const metres = 6_371_000 * RAD;

  return [(b[0] - a[0]) * metres * Math.cos(((a[1] + b[1]) / 2) * RAD), (b[1] - a[1]) * metres];
};

/** The camera of a packet, as a projector throws it (`undefined` without the sensor's place, altitude and field of
 * view across). It looks at the frame's center where the packet gives it, at the altitude `groundAt` gives there (the
 * map's relief), else the packet's: the platform's and the sensor's angles of a packet often disagree with its
 * center by degrees, which at kilometres is the image elsewhere. Else, and for its roll, the platform's heading, pitch
 * and roll composed with the sensor's azimuth, elevation and roll relative to it. Its range a half again the distance
 * to the center (the slant range, else 10 km) */
export const klvCamera = (
  { platform, sensor, frameCenter }: KlvFrame,
  groundAt?: (lonLat: LonLat) => number | undefined,
): ProjectorCamera | undefined => {
  const { position, altitude, horizontalFov } = sensor;

  if (!position || altitude === undefined || horizontalFov === undefined) return undefined;

  const attitude = multiply(
    rotation(platform.heading ?? 0, platform.pitch ?? 0, platform.roll ?? 0),
    rotation(sensor.azimuth ?? 0, sensor.elevation ?? 0, sensor.roll ?? 0),
  );
  // The camera's axes in north-east-down: forward, right, down
  const right = column(attitude, 1);
  const down = column(attitude, 2);
  const center = frameCenter && (groundAt?.(frameCenter.position) ?? frameCenter.altitude);
  const toCenter: Vec | undefined =
    frameCenter && center !== undefined
      ? (([east, north]) => [north, east, altitude - center])(offset(position, frameCenter.position))
      : undefined;
  const length = toCenter && Math.hypot(...toCenter);
  const forward: Vec =
    toCenter && length ? [toCenter[0] / length, toCenter[1] / length, toCenter[2] / length] : column(attitude, 0);
  const tilt = Math.asin(Math.max(-1, Math.min(1, -forward[2]))) / RAD;
  const straightDown = Math.abs(forward[2]) > 0.9999;
  // Straight down, the heading is where the image's top points
  const ahead: Vec = straightDown ? [-down[0], -down[1], 0] : forward;
  const direction = (Math.atan2(ahead[1], ahead[0]) / RAD + 360) % 360;
  // The roll, from the angles alone: their right unrolled (level, across where they look) and their down unrolled,
  // the roll turning the one towards the other
  const looking = column(attitude, 0);
  const across = Math.atan2(looking[1], looking[0]);
  const level: Vec = [-Math.sin(across), Math.cos(across), 0];
  const roll =
    straightDown || Math.abs(looking[2]) > 0.9999
      ? 0
      : Math.atan2(dot(right, cross(looking, level)), dot(right, level)) / RAD;
  const reach = length ?? sensor.slantRange ?? 10_000;

  return {
    position,
    height: altitude,
    altitudeReference: 'sea',
    range: Math.max(1000, 1.5 * reach),
    direction,
    tilt,
    roll,
    fov: horizontalFov,
    ...(sensor.verticalFov !== undefined ? { verticalFov: sensor.verticalFov } : {}),
  };
};

/** The shortest turn from `a` to `b`, degrees */
const turn = (a: number, b: number) => ((((b - a) % 360) + 540) % 360) - 180;

/** The camera at `time` (seconds) of `frames` (in the order of their times): between the two packets round it,
 * interpolated; before the first and after the last, theirs */
export const klvCameraAt = (
  frames: readonly KlvFrame[],
  time: number,
  groundAt?: (lonLat: LonLat) => number | undefined,
): ProjectorCamera | undefined => {
  // The packets with a camera round `time`: its own computed for those two only, as a video plays
  const placed = frames.filter((f) => f.sensor.position && f.sensor.altitude !== undefined);
  const next = placed.findIndex((f) => f.time > time);
  // Past the last: the last alone; before the first: the first alone
  const [first, second] = next < 0 ? [placed.at(-1)] : [placed[next - 1] ?? placed[next], placed[next]];
  const before = first && { time: first.time, camera: klvCamera(first, groundAt) };
  const after = second && { time: second.time, camera: klvCamera(second, groundAt) };

  if (!before?.camera || !after?.camera || after.time <= before.time) return before?.camera ?? after?.camera;

  const f = (time - before.time) / (after.time - before.time);
  const [a, b] = [before.camera, after.camera];
  const mix = (x = 0, y = 0) => x + (y - x) * f;
  const angle = (x = 0, y = 0) => (((x + turn(x, y) * f) % 360) + 360) % 360;

  return {
    ...a,
    position: [mix(a.position[0], b.position[0]), mix(a.position[1], b.position[1])],
    height: mix(a.height, b.height),
    range: mix(a.range, b.range),
    direction: angle(a.direction, b.direction),
    tilt: mix(a.tilt, b.tilt),
    roll: turn(0, angle(a.roll, b.roll)),
    fov: mix(a.fov, b.fov),
    ...(a.verticalFov !== undefined && b.verticalFov !== undefined
      ? { verticalFov: mix(a.verticalFov, b.verticalFov) }
      : {}),
  };
};
