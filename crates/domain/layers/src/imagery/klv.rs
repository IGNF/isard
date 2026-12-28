//! KLV metadata of drone and aircraft videos (MISB ST 0601, the UAS Datalink Local Set): its packets read from an
//! MPEG-TS stream (the metadata's elementary stream, timed by its PES time stamps) or from a stream of packets alone
//! (timed by their Precision Time Stamp), each the platform's attitude, the sensor's place, angles and fields of view;
//! the camera a frame was taken from, as a projector throws it (`ProjectorCamera`).

use super::projector::ProjectorCamera;
use glam::{DMat3, DVec3};
use isard_map::ground::AltitudeReference;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One packet of a video's metadata: when, the platform and its sensor (degrees and metres; `None` where the packet
/// does not say)
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "formats", module = "imagery", json))]
pub struct KlvFrame {
    /// Seconds from the video's start (its first frame's time stamp), or from the first packet's without the video's
    pub time: f64,
    /// Microseconds since 1970 (the Precision Time Stamp), where given
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<f64>,
    /// The platform's heading (degrees clockwise from north), pitch (above the horizon) and roll (right wing down)
    #[cfg_attr(isard_api, api(ts = "KlvPlatform"))]
    pub platform: Platform,
    /// Where the sensor is and where it looks
    #[cfg_attr(isard_api, api(ts = "KlvSensor"))]
    pub sensor: Sensor,
    /// The point at the middle of the frame, on the ground
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(isard_api, api(ts = "KlvFrameCenter"))]
    pub frame_center: Option<FrameCenter>,
}

/// The platform's attitude (degrees)
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json, name = "KlvPlatform"))]
pub struct Platform {
    /// Clockwise from north
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<f64>,
    /// Above the horizon
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
    /// Right wing down
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<f64>,
}

/// The sensor: where it is (its altitude above sea level, metres), where it looks relative to the platform (azimuth
/// clockwise, elevation above the platform's plane, roll), its fields of view across and up, its slant range to the
/// frame's center (metres)
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json, name = "KlvSensor"))]
pub struct Sensor {
    /// Longitude, latitude (degrees)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: Option<[f64; 2]>,
    /// Metres above sea level
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
    /// Degrees clockwise from the platform's heading
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azimuth: Option<f64>,
    /// Degrees above the platform's plane
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<f64>,
    /// Degrees about its axis
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<f64>,
    /// Field of view across (degrees)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizontal_fov: Option<f64>,
    /// Field of view up and down (degrees)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f64>,
    /// Metres to the frame's center
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slant_range: Option<f64>,
}

/// The point at the middle of the frame, on the ground
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json, name = "KlvFrameCenter"))]
pub struct FrameCenter {
    /// Longitude, latitude (degrees)
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: [f64; 2],
    /// Metres above sea level
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
}

/// The UAS Datalink Local Set's Universal Label
const UAS_LS: [u8; 16] = [
    0x06, 0x0e, 0x2b, 0x34, 0x02, 0x0b, 0x01, 0x01, 0x0e, 0x01, 0x03, 0x01, 0x01, 0x00, 0x00, 0x00,
];
const TS_PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// The PES clock: 90 kHz
const PES_HZ: f64 = 90_000.0;
/// Video stream types of a PMT: MPEG-1 and 2, MPEG-4 part 2, H.264, H.265
const VIDEO_TYPES: [u8; 5] = [0x01, 0x02, 0x10, 0x1b, 0x24];

/// The byte at `at`, 0 past the end
fn byte(data: &[u8], at: usize) -> u8 {
    data.get(at).copied().unwrap_or(0)
}

/// The bytes from `start`, `length` long, cut at the end
fn slice(data: &[u8], start: usize, length: usize) -> &[u8] {
    let start = start.min(data.len());

    &data[start..start.saturating_add(length).min(data.len())]
}

/// Big-endian bytes as an unsigned integer (exact up to 2⁵³)
fn unsigned(bytes: &[u8]) -> f64 {
    bytes.iter().fold(0.0, |value, &b| value * 256.0 + f64::from(b))
}

/// An integer's value scaled to its range (ST 0601's mapping), signed or not, its range `min`..`max`; the signed ones'
/// smallest value (an error) `None`
fn mapped(bytes: &[u8], signed: bool, (min, max): (f64, f64)) -> Option<f64> {
    if bytes.is_empty() || bytes.len() > 6 {
        return None;
    }

    let raw = bytes.iter().fold(0i64, |value, &b| value * 256 + i64::from(b));
    let full = 1i64 << (8 * bytes.len());

    if !signed {
        return Some(min + raw as f64 * (max - min) / (full - 1) as f64);
    }

    let value = if raw >= full / 2 { raw - full } else { raw };

    if value == -full / 2 {
        return None;
    }

    Some(value as f64 * (max - min) / (full - 2) as f64)
}

/// A BER length at `at`: the length and where the value starts
fn ber_length(data: &[u8], at: usize) -> (usize, usize) {
    let first = byte(data, at);

    if first < 0x80 {
        return (usize::from(first), at + 1);
    }

    let count = usize::from(first & 0x7f);

    (unsigned(slice(data, at + 1, count)) as usize, at + 1 + count)
}

/// A BER-OID tag at `at`: the tag and where its length starts
fn ber_tag(data: &[u8], at: usize) -> (u64, usize) {
    let mut tag = 0u64;
    let mut i = at;

    while i < data.len() {
        let b = data[i];

        tag = tag.wrapping_mul(128) + u64::from(b & 0x7f);

        if b < 0x80 {
            break;
        }

        i += 1;
    }

    (tag, i + 1)
}

/// A Local Set's items, by tag (the last of a tag repeated)
fn items(set: &[u8]) -> HashMap<u64, &[u8]> {
    let mut found = HashMap::new();
    let mut at = 0;

    while at < set.len() {
        let (tag, length_at) = ber_tag(set, at);
        let (length, start) = ber_length(set, length_at);

        found.insert(tag, slice(set, start, length));
        at = start + length;
    }

    found
}

/// A packet's values (its `time` set by its caller)
fn frame_of(set: &HashMap<u64, &[u8]>) -> KlvFrame {
    let value = |tag: u64, signed: bool, range: (f64, f64)| set.get(&tag).and_then(|b| mapped(b, signed, range));
    let latitude = value(13, true, (-90.0, 90.0));
    let longitude = value(14, true, (-180.0, 180.0));
    let center_latitude = value(23, true, (-90.0, 90.0));
    let center_longitude = value(24, true, (-180.0, 180.0));

    KlvFrame {
        time: 0.0,
        timestamp: set.get(&2).filter(|b| !b.is_empty()).map(|b| unsigned(b)),
        platform: Platform {
            heading: value(5, false, (0.0, 360.0)),
            // The full ranges (tags 90, 91) where given, else the short ones
            pitch: value(90, true, (-90.0, 90.0)).or_else(|| value(6, true, (-20.0, 20.0))),
            roll: value(91, true, (-90.0, 90.0)).or_else(|| value(7, true, (-50.0, 50.0))),
        },
        sensor: Sensor {
            position: longitude.zip(latitude).map(|(lon, lat)| [lon, lat]),
            altitude: value(15, false, (-900.0, 19_000.0)),
            azimuth: value(18, false, (0.0, 360.0)),
            elevation: value(19, true, (-180.0, 180.0)),
            roll: value(20, false, (0.0, 360.0)),
            horizontal_fov: value(16, false, (0.0, 180.0)),
            vertical_fov: value(17, false, (0.0, 180.0)),
            slant_range: value(21, false, (0.0, 5_000_000.0)),
        },
        frame_center: center_longitude.zip(center_latitude).map(|(lon, lat)| FrameCenter {
            position: [lon, lat],
            altitude: value(25, false, (-900.0, 19_000.0)),
        }),
    }
}

/// Where the UAS Local Set's key starts in `data` from `from`
fn key_at(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(UAS_LS.len())
        .position(|w| w == UAS_LS)
        .map(|i| from + i)
}

/// The UAS Local Sets in `data` (packets one after another, or within other bytes)
fn local_sets(data: &[u8]) -> Vec<&[u8]> {
    let mut sets = Vec::new();
    let mut at = key_at(data, 0);

    while let Some(key) = at {
        let (length, start) = ber_length(data, key + UAS_LS.len());

        if start + length > data.len() {
            break;
        }

        sets.push(&data[start..start + length]);
        at = key_at(data, start + length);
    }

    sets
}

/// A PES packet's time stamp (its PTS, 90 kHz), if it has one
fn pes_time(pes: &[u8]) -> Option<f64> {
    if byte(pes, 0) != 0 || byte(pes, 1) != 0 || byte(pes, 2) != 1 || byte(pes, 7) & 0x80 == 0 {
        return None;
    }

    let p = |i: usize| f64::from(byte(pes, 9 + i));

    Some(
        f64::from(byte(pes, 9) & 0x0e) * 2f64.powi(29)
            + p(1) * 2f64.powi(22)
            + f64::from(byte(pes, 11) >> 1) * 2f64.powi(15)
            + p(3) * 2f64.powi(7)
            + f64::from(byte(pes, 13) >> 1),
    )
}

/// A PES packet's payload, past its header
fn pes_payload(pes: &[u8]) -> &[u8] {
    if byte(pes, 0) == 0 && byte(pes, 1) == 0 && byte(pes, 2) == 1 {
        pes.get(9 + usize::from(byte(pes, 8))..).unwrap_or(&[])
    } else {
        pes
    }
}

/// Whether `data` is an MPEG-TS stream: its sync byte every 188 bytes
fn is_transport_stream(data: &[u8]) -> bool {
    data.len() >= 3 * TS_PACKET && (0..3).all(|k| data[k * TS_PACKET] == SYNC)
}

/// A section's (PAT, PMT) bytes past its pointer, and where its entries end (its CRC left out)
fn section(payload: &[u8]) -> (&[u8], usize) {
    let bytes = payload.get(1 + usize::from(byte(payload, 0))..).unwrap_or(&[]);
    let length = (usize::from(byte(bytes, 1) & 0x0f) << 8) | usize::from(byte(bytes, 2));

    (bytes, (3 + length).saturating_sub(4).min(bytes.len()))
}

/// A PES packet of the metadata: its bytes, its own time stamp, the video's last before it
struct MetadataPes {
    bytes: Vec<u8>,
    video_pts: Option<f64>,
}

/// The PES packets of an MPEG-TS stream's other streams than the video (whole, header included), and the video's
/// first time stamp; the video's own bytes skipped, its time stamps alone read
fn metadata_streams(data: &[u8]) -> (Vec<MetadataPes>, Option<f64>) {
    let mut open: HashMap<u16, usize> = HashMap::new();
    let mut packets: Vec<MetadataPes> = Vec::new();
    let mut pmts: Vec<u16> = Vec::new();
    let mut video: Vec<u16> = Vec::new();
    let mut video_start = None;
    let mut video_pts = None;

    for packet in data.as_chunks::<TS_PACKET>().0 {
        if packet[0] != SYNC {
            continue;
        }

        let start = packet[1] & 0x40 != 0;
        let pid = (u16::from(packet[1] & 0x1f) << 8) | u16::from(packet[2]);
        let adaptation = (packet[3] >> 4) & 0x3;

        if adaptation & 1 == 0 {
            continue;
        }

        let from = if adaptation == 3 { 5 + usize::from(packet[4]) } else { 4 };
        let payload = packet.get(from..).unwrap_or(&[]);

        if pid == 0 && start {
            // The PAT: each program's PMT
            let (bytes, end) = section(payload);

            for i in (8..).step_by(4).take_while(|i| i + 4 <= end) {
                if (u16::from(byte(bytes, i)) << 8) + u16::from(byte(bytes, i + 1)) != 0 {
                    pmts.push((u16::from(byte(bytes, i + 2) & 0x1f) << 8) | u16::from(byte(bytes, i + 3)));
                }
            }
        } else if pmts.contains(&pid) && start {
            // A PMT: its video streams
            let (bytes, end) = section(payload);
            let info = (usize::from(byte(bytes, 10) & 0x0f) << 8) | usize::from(byte(bytes, 11));
            let mut i = 12 + info;

            while i + 5 <= end {
                if VIDEO_TYPES.contains(&byte(bytes, i)) {
                    video.push((u16::from(byte(bytes, i + 1) & 0x1f) << 8) | u16::from(byte(bytes, i + 2)));
                }

                i += 5 + ((usize::from(byte(bytes, i + 3) & 0x0f) << 8) | usize::from(byte(bytes, i + 4)));
            }
        } else if video.contains(&pid) {
            if let Some(pts) = start.then(|| pes_time(payload)).flatten() {
                video_start.get_or_insert(pts);
                video_pts = Some(pts);
            }
        } else if pid != 0x1fff && pid != 0 && !pmts.contains(&pid) {
            if start {
                open.insert(pid, packets.len());
                packets.push(MetadataPes {
                    bytes: Vec::new(),
                    video_pts,
                });
            }

            if let Some(&k) = open.get(&pid) {
                packets[k].bytes.extend_from_slice(payload);
            }
        }
    }

    (packets, video_start)
}

/// The packets of an MPEG-TS stream, timed from the video's first frame: by their own PES time stamp (synchronous
/// metadata), else by the video's last before them in the stream (asynchronous, as players show them), else by their
/// Precision Time Stamp from the first
fn from_transport_stream(data: &[u8]) -> Vec<KlvFrame> {
    let (packets, video_start) = metadata_streams(data);
    let timed: Vec<(Option<f64>, KlvFrame)> = packets
        .iter()
        .flat_map(|pes| {
            let pts = pes_time(&pes.bytes).or(pes.video_pts);

            local_sets(pes_payload(&pes.bytes))
                .into_iter()
                .map(move |set| (pts, frame_of(&items(set))))
        })
        .collect();
    let first_stamp = timed.iter().find_map(|(_, f)| f.timestamp);
    let first_pts = video_start.or_else(|| timed.iter().find_map(|(pts, _)| *pts));
    let mut frames: Vec<KlvFrame> = timed
        .into_iter()
        .map(|(pts, frame)| KlvFrame {
            time: match (pts, first_pts) {
                (Some(pts), Some(first)) => (pts - first) / PES_HZ,
                _ => (frame.timestamp.unwrap_or(0.0) - first_stamp.unwrap_or(0.0)) / 1e6,
            },
            ..frame
        })
        .collect();

    frames.sort_by(|a, b| a.time.total_cmp(&b.time));

    frames
}

/// The packets of a stream of KLV packets alone, timed by their Precision Time Stamp from the first
fn from_packets(data: &[u8]) -> Vec<KlvFrame> {
    let frames: Vec<KlvFrame> = local_sets(data).into_iter().map(|set| frame_of(&items(set))).collect();
    let first = frames.iter().find_map(|f| f.timestamp).unwrap_or(0.0);

    frames
        .into_iter()
        .map(|frame| KlvFrame {
            time: (frame.timestamp.unwrap_or(first) - first) / 1e6,
            ..frame
        })
        .collect()
}

/// The KLV packets (MISB ST 0601) of a video's metadata: an MPEG-TS stream (the video's own file, its metadata's
/// elementary stream read, timed from its first video frame) or a stream of packets alone (timed by their Precision
/// Time Stamp from the first); in the order of their times
#[must_use]
pub fn parse(data: &[u8]) -> Vec<KlvFrame> {
    if is_transport_stream(data) {
        from_transport_stream(data)
    } else {
        from_packets(data)
    }
}

/// A rotation about z (yaw), then y (pitch), then x (roll), in north-east-down axes (degrees)
fn rotation(yaw: f64, pitch: f64, roll: f64) -> DMat3 {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sr, cr) = roll.to_radians().sin_cos();

    DMat3::from_cols(
        DVec3::new(cy * cp, sy * cp, -sp),
        DVec3::new(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr),
        DVec3::new(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr),
    )
}

/// Metres along the ground from `a` to `b` (degrees), east and north: a flat approximation, near enough within the
/// tens of kilometres a sensor sees
fn offset(a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let metres = 6_371_000.0 * 1f64.to_radians();

    (
        (b[0] - a[0]) * metres * f64::midpoint(a[1], b[1]).to_radians().cos(),
        (b[1] - a[1]) * metres,
    )
}

/// The camera of a packet, as a projector throws it (`None` without the sensor's place, altitude and field of view
/// across). It looks at the frame's center where the packet gives it, at the altitude above the sea, as the sensor's,
/// that `ground_at` gives there (the map's relief), else the packet's: the platform's and the sensor's angles of a
/// packet often disagree with its center by degrees, which at kilometres is the image elsewhere. Else, and for its
/// roll, the platform's heading, pitch and roll composed with the sensor's azimuth, elevation and roll relative to it.
/// Its range a half again the distance to the center (the slant range, else 10 km)
#[must_use]
pub fn camera(frame: &KlvFrame, ground_at: Option<&dyn Fn([f64; 2]) -> Option<f64>>) -> Option<ProjectorCamera> {
    let (sensor, platform) = (&frame.sensor, &frame.platform);
    let (position, altitude, fov) = (sensor.position?, sensor.altitude?, sensor.horizontal_fov?);
    let orientation = rotation(
        platform.heading.unwrap_or(0.0),
        platform.pitch.unwrap_or(0.0),
        platform.roll.unwrap_or(0.0),
    ) * rotation(
        sensor.azimuth.unwrap_or(0.0),
        sensor.elevation.unwrap_or(0.0),
        sensor.roll.unwrap_or(0.0),
    );
    // The camera's axes in north-east-down: forward (`looking`), right, down
    let (looking, right, down) = (orientation.x_axis, orientation.y_axis, orientation.z_axis);
    let to_center = frame.frame_center.and_then(|center| {
        let ground = ground_at.and_then(|at| at(center.position)).or(center.altitude)?;
        let (east, north) = offset(position, center.position);

        Some(DVec3::new(north, east, altitude - ground))
    });
    let length = to_center.map(DVec3::length);
    let forward = match (to_center, length) {
        (Some(to_center), Some(length)) if length != 0.0 => to_center / length,
        _ => looking,
    };
    let tilt = (-forward.z).clamp(-1.0, 1.0).asin().to_degrees();
    let straight_down = forward.z.abs() > 0.9999;
    // Straight down, the heading is where the image's top points
    let ahead = if straight_down {
        DVec3::new(-down.x, -down.y, 0.0)
    } else {
        forward
    };
    let direction = (ahead.y.atan2(ahead.x).to_degrees() + 360.0) % 360.0;
    // The roll, from the angles alone: their right unrolled (level, across where they look) and their down unrolled,
    // the roll turning the one towards the other
    let across = looking.y.atan2(looking.x);
    let level = DVec3::new(-across.sin(), across.cos(), 0.0);
    let roll = if straight_down || looking.z.abs() > 0.9999 {
        0.0
    } else {
        right.dot(looking.cross(level)).atan2(right.dot(level)).to_degrees()
    };
    let reach = length.or(sensor.slant_range).unwrap_or(10_000.0);

    Some(ProjectorCamera {
        position,
        height: Some(altitude),
        altitude_reference: Some(AltitudeReference::Sea),
        range: Some((1.5 * reach).max(1000.0)),
        direction: Some(direction),
        tilt: Some(tilt),
        roll: Some(roll),
        fov: Some(fov),
        vertical_fov: sensor.vertical_fov,
    })
}

/// The shortest turn from `a` to `b`, degrees
fn turn(a: f64, b: f64) -> f64 {
    (((b - a) % 360.0 + 540.0) % 360.0) - 180.0
}

/// The camera at `time` (seconds) of `frames` (in the order of their times): between the two packets round it,
/// interpolated; before the first and after the last, theirs
#[must_use]
pub fn camera_at(
    frames: &[KlvFrame],
    time: f64,
    ground_at: Option<&dyn Fn([f64; 2]) -> Option<f64>>,
) -> Option<ProjectorCamera> {
    // The packets with a camera round `time`: its own computed for those two only, as a video plays
    let placed: Vec<&KlvFrame> = frames
        .iter()
        .filter(|f| f.sensor.position.is_some() && f.sensor.altitude.is_some())
        .collect();
    let (first, second) = match placed.iter().position(|f| f.time > time) {
        // Past the last: the last alone; before the first: the first alone
        None => (placed.last().copied(), None),
        Some(next) => (
            next.checked_sub(1)
                .and_then(|i| placed.get(i))
                .or(placed.get(next))
                .copied(),
            placed.get(next).copied(),
        ),
    };
    let before = first.map(|f| (f.time, camera(f, ground_at)));
    let after = second.map(|f| (f.time, camera(f, ground_at)));

    let (Some((t0, Some(a))), Some((t1, Some(b)))) = (before, after) else {
        return before.and_then(|(_, c)| c).or_else(|| after.and_then(|(_, c)| c));
    };

    if t1 <= t0 {
        return Some(a);
    }

    let f = (time - t0) / (t1 - t0);
    let mix = |x: Option<f64>, y: Option<f64>| {
        let x = x.unwrap_or(0.0);

        x + (y.unwrap_or(0.0) - x) * f
    };
    let angle = |x: Option<f64>, y: Option<f64>| {
        let (x, y) = (x.unwrap_or(0.0), y.unwrap_or(0.0));

        ((x + turn(x, y) * f) % 360.0 + 360.0) % 360.0
    };

    Some(ProjectorCamera {
        position: [
            mix(Some(a.position[0]), Some(b.position[0])),
            mix(Some(a.position[1]), Some(b.position[1])),
        ],
        height: Some(mix(a.height, b.height)),
        range: Some(mix(a.range, b.range)),
        direction: Some(angle(a.direction, b.direction)),
        tilt: Some(mix(a.tilt, b.tilt)),
        roll: Some(turn(0.0, angle(a.roll, b.roll))),
        fov: Some(mix(a.fov, b.fov)),
        vertical_fov: match (a.vertical_fov, b.vertical_fov) {
            (Some(_), Some(_)) => Some(mix(a.vertical_fov, b.vertical_fov)),
            _ => a.vertical_fov,
        },
        ..a
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_value_at_its_smallest_is_an_error() {
        assert_eq!(mapped(&[0x80, 0x00], true, (-20.0, 20.0)), None);
        assert_eq!(mapped(&[], false, (0.0, 360.0)), None);
        assert!((mapped(&[0xff, 0xff], false, (0.0, 360.0)).unwrap() - 360.0).abs() < 1e-12);
    }

    #[test]
    fn a_long_ber_length_and_a_two_byte_tag() {
        assert_eq!(ber_length(&[0x82, 0x01, 0x02], 0), (258, 3));
        assert_eq!(ber_tag(&[0x81, 0x01], 0), (129, 2));
    }
}
