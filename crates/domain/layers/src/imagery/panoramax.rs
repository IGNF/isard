//! Panoramax (<https://panoramax.fr>), the open street-level photos of the IGN and OpenStreetMap France, through its
//! STAC API read by the `Fetch` port: a photo by its id, the photos of a sequence page after page (all of them from
//! its first, or around one photo), and a photo as a photo standing where it was taken or as a 360° panorama. Its
//! sequences and photos on the map are its own vector tiles and their style (the SDK's `panoramaxStyle`). Its API
//! answers any page (CORS), no key.

use super::photo::{Projection, UNKNOWN_ASPECT, UNKNOWN_FOV};
use isard_system::url::component;
use isard_system::{Fetch, IntoBytes, Request};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The IGN's Panoramax instance. The SDK's `panoramaxStyle` defaults to it too (`PANORAMAX_API`,
/// `packages/typescript/src/imagery/panoramax.ts`, a plain constant so that a style asks no module): a TypeScript test
/// (`packages/typescript/test/imagery/photos.test.ts`) keeps the two the same
pub const API: &str = "https://panoramax.ign.fr/api";

/// Photos of a sequence read at most when the page does not say (`SequenceOptions::max`)
const MAX_PICTURES: usize = 2000;

/// A Panoramax photo: where and when it was taken, the way it looked, its images, who took it and its licence
#[cfg_attr(isard_api, api(record, module = "panoramax", json, name = "PanoramaxPicture"))]
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    /// Its id in Panoramax
    pub id: String,
    /// Its sequence
    pub sequence: String,
    /// Where it was taken
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub lon_lat: [f64; 2],
    /// When it was taken (ISO 8601, its time zone's)
    pub date: String,
    /// Degrees clockwise from the north of its middle
    pub heading: f64,
    /// A flat photo, or a 360° one (equirectangular)
    #[cfg_attr(isard_api, api(ts = "'flat' | 'equirectangular'"))]
    pub projection: Projection,
    /// Its field of view across, degrees (360 for a 360° photo)
    pub fov: f64,
    /// Its width over its height (its camera's sensor; 4 / 3 when unknown)
    pub aspect: f64,
    /// Its images: 2048 pixels across (`sd`), the original (`hd`), 500 pixels (`thumbnail`)
    #[cfg_attr(isard_api, api(ts = "{ sd: string; hd: string; thumbnail: string }"))]
    pub images: Images,
    /// Who took it (an account or an organization)
    pub producer: String,
    /// Its licence's id (`etalab-2.0`, `CC-BY-SA-4.0`…)
    pub license: String,
    /// The photo before it in its sequence
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    /// The photo after it in its sequence
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// A photo's images
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Images {
    /// 2048 pixels across
    pub sd: String,
    /// The original
    pub hd: String,
    /// 500 pixels across
    pub thumbnail: String,
}

/// Where `sequence` reads a sequence
#[cfg_attr(
    isard_api,
    api(record, module = "panoramax", json, name = "PanoramaxSequenceOptions")
)]
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct SequenceOptions {
    /// The instance's STAC API (default the IGN's)
    pub api: Option<String>,
    /// Photos at most (default 2000)
    pub max: Option<usize>,
    /// A photo's id: the photos around it, half before and half after (a long sequence: a survey car's day), instead
    /// of the sequence's first
    pub around: Option<String>,
}

/// A photo as `map.addPhoto` takes it: its image of 2048 pixels across, where it was taken, facing its way
#[cfg_attr(isard_api, api(record, module = "panoramax", json, name = "PanoramaxPhoto"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    /// Its image of 2048 pixels across
    pub url: String,
    /// Where it was taken
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub lon_lat: [f64; 2],
    /// Degrees clockwise from the north of its middle
    pub heading: f64,
    /// A flat photo, or a 360° one
    #[cfg_attr(isard_api, api(ts = "'flat' | 'equirectangular'"))]
    pub projection: Projection,
    /// Its field of view across, degrees
    pub fov: f64,
}

/// A 360° photo (an equirectangular image) as `map.addPanoramas({ photos })` takes it: where it was taken and the way
/// its middle faces
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanoramaPhoto {
    /// Its image (JPEG, PNG), its middle the photo's `heading`, its top straight up
    pub url: String,
    /// Where it was taken
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub lon_lat: [f64; 2],
    /// Degrees clockwise from north of its middle (0 by default)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<f64>,
    /// Metres of its camera above the ground (2.5 by default)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Its id in the walk (its index by default)
    #[cfg_attr(isard_api, api(ts = "number | string"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<super::read::Id>,
}

/// A photo by its id (a picture's `id` in its tiles), from the instance's STAC API (`api`, default the IGN's)
///
/// # Errors
///
/// The request failed, or the instance has no such photo
pub async fn picture<F: Fetch<Body: IntoBytes>>(fetch: &F, id: &str, api: Option<&str>) -> Result<Picture, String> {
    let url = format!("{}/search?ids={}", api.unwrap_or(API), component(id));
    let body = json(fetch, &url).await?;

    body.get("features")
        .and_then(|features| features.get(0))
        .and_then(picture_of)
        .ok_or_else(|| format!("no Panoramax photo {id}"))
}

/// The photos of a sequence in their order (its STAC items, page after page), `max` at most: from its first, or
/// `around` a photo (the page holding it, then those before and after)
///
/// # Errors
///
/// A page could not be read
pub async fn sequence<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    sequence: &str,
    options: &SequenceOptions,
) -> Result<Vec<Picture>, String> {
    let max = options.max.unwrap_or(MAX_PICTURES);
    let around = options.around.as_deref();
    let items = format!(
        "{}/collections/{}/items?limit=500",
        options.api.as_deref().unwrap_or(API),
        component(sequence)
    );
    let first = match around {
        Some(id) => page(fetch, &format!("{items}&withPicture={}", component(id))).await?,
        None => page(fetch, &items).await?,
    };
    let mut pictures = first.pictures;
    // Where the photo asked for is: as many before it, and after it, as half `max`
    let at = |pictures: &[Picture]| around.and_then(|id| pictures.iter().position(|p| p.id == id));
    let mut previous = if around.is_some() { first.previous } else { None };
    let mut next = first.next;

    while let Some(url) = previous.take()
        && at(&pictures).is_some_and(|i| i < max / 2)
    {
        let before = page(fetch, &url).await?;

        pictures.splice(0..0, before.pictures);
        previous = before.previous;
    }
    loop {
        let after = at(&pictures).map_or(pictures.len(), |i| pictures.len() - i - 1);
        let wanted = if around.is_some() { max.div_ceil(2) } else { max };

        let Some(url) = next.take().filter(|_| after < wanted) else {
            break;
        };
        let later = page(fetch, &url).await?;

        pictures.extend(later.pictures);
        next = later.next;
    }

    let start = at(&pictures)
        .unwrap_or(0)
        .saturating_sub(max / 2)
        .min(pictures.len().saturating_sub(max));

    Ok(pictures.into_iter().skip(start).take(max).collect())
}

/// A photo as `map.addPhoto` takes it
#[must_use]
pub fn photo(picture: &Picture) -> Photo {
    Photo {
        url: picture.images.sd.clone(),
        lon_lat: picture.lon_lat,
        heading: picture.heading,
        projection: picture.projection,
        fov: picture.fov,
    }
}

/// The 360° photos among `pictures` as `map.addPanoramas({ photos })` takes them: their images of 2048 pixels across,
/// where they were taken, their middles facing their headings
#[must_use]
pub fn panoramas(pictures: &[Picture]) -> Vec<PanoramaPhoto> {
    pictures
        .iter()
        .filter(|p| p.projection == Projection::Equirectangular)
        .map(|p| PanoramaPhoto {
            url: p.images.sd.clone(),
            lon_lat: p.lon_lat,
            heading: Some(p.heading),
            height: None,
            id: Some(super::read::Id::Text(p.id.clone())),
        })
        .collect()
}

/// A page of a sequence's STAC items: its photos, the pages before and after it
struct Page {
    pictures: Vec<Picture>,
    previous: Option<String>,
    next: Option<String>,
}

async fn page<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Page, String> {
    let body = json(fetch, url).await?;
    let items = body.get("features").and_then(Value::as_array);

    Ok(Page {
        pictures: items.into_iter().flatten().filter_map(picture_of).collect(),
        previous: link(body.get("links"), "prev"),
        next: link(body.get("links"), "next"),
    })
}

/// The JSON at a URL
async fn json<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Value, String> {
    let body = fetch
        .fetch(&Request::new(url))
        .await
        .map_err(|error| format!("{url}: {error}"))?
        .ok_or_else(|| format!("{url}: nothing there"))?;

    serde_json::from_slice(&body.into_bytes()).map_err(|error| format!("{url}: {error}"))
}

/// A value of a record as text, empty without
fn text<'a>(record: &'a Value, key: &str) -> &'a str {
    record.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The URL of a STAC link (`next`, `prev`…)
fn link(links: Option<&Value>, rel: &str) -> Option<String> {
    links?
        .as_array()?
        .iter()
        .find(|l| l.get("rel").and_then(Value::as_str) == Some(rel))
        .map(|l| text(l, "href"))
        .filter(|href| !href.is_empty())
        .map(str::to_owned)
}

/// The id of a photo a STAC link points to (`…/items/<id>`)
fn linked_id(links: Option<&Value>, rel: &str) -> Option<String> {
    link(links, rel)?
        .rsplit('/')
        .next()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// A photo from its STAC item (`/search?ids=…`)
fn picture_of(item: &Value) -> Option<Picture> {
    let properties = item.get("properties")?;
    let assets = item.get("assets")?;
    let coordinates = item.get("geometry")?.get("coordinates")?;
    let (lon, lat) = (coordinates.get(0)?.as_f64()?, coordinates.get(1)?.as_f64()?);
    let camera = properties.get("pers:interior_orientation");
    let fov = camera
        .and_then(|c| c.get("field_of_view"))
        .and_then(Value::as_f64)
        .unwrap_or(UNKNOWN_FOV);
    let sensor = camera.and_then(|c| c.get("sensor_array_dimensions"));
    let side = |i: usize| sensor.and_then(|s| s.get(i)).and_then(Value::as_f64);
    let aspect = match (side(0), side(1)) {
        (Some(width), Some(height)) if height > 0.0 => width / height,
        _ => UNKNOWN_ASPECT,
    };
    let href = |name: &str| assets.get(name).map(|a| text(a, "href")).unwrap_or_default().to_owned();
    let date = Some(text(properties, "datetimetz"))
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| text(properties, "datetime"));

    Some(Picture {
        id: text(item, "id").to_owned(),
        sequence: text(item, "collection").to_owned(),
        lon_lat: [lon, lat],
        date: date.to_owned(),
        heading: properties.get("view:azimuth").and_then(Value::as_f64).unwrap_or(0.0),
        projection: if fov >= 360.0 {
            Projection::Equirectangular
        } else {
            Projection::Flat
        },
        fov,
        aspect,
        images: Images {
            sd: href("sd"),
            hd: href("hd"),
            thumbnail: href("thumb"),
        },
        producer: text(properties, "geovisio:producer").to_owned(),
        license: text(properties, "license").to_owned(),
        previous: linked_id(item.get("links"), "prev"),
        next: linked_id(item.get("links"), "next"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_without_its_camera_is_flat_70_degrees_across_at_4_by_3() {
        let item = serde_json::json!({
            "id": "a",
            "collection": "s",
            "geometry": { "coordinates": [2.33, 48.87] },
            "properties": { "datetime": "2024-01-01T00:00:00Z" },
            "assets": {},
            "links": [{ "rel": "prev", "href": "https://p/api/collections/s/items/z" }],
        });
        let picture = picture_of(&item).expect("a photo");

        assert_eq!((picture.projection, picture.fov), (Projection::Flat, 70.0));
        assert!((picture.aspect - 4.0 / 3.0).abs() < 1e-12);
        assert_eq!(picture.date, "2024-01-01T00:00:00Z");
        assert_eq!(picture.previous.as_deref(), Some("z"));
        assert_eq!(picture.next, None);
    }

    #[test]
    fn only_the_360_degree_photos_are_panoramas() {
        let picture = |id: &str, projection: Projection| Picture {
            id: id.to_owned(),
            sequence: "s".to_owned(),
            lon_lat: [2.33, 48.87],
            date: String::new(),
            heading: 30.0,
            projection,
            fov: 360.0,
            aspect: 2.0,
            images: Images {
                sd: format!("{id}.jpg"),
                hd: String::new(),
                thumbnail: String::new(),
            },
            producer: String::new(),
            license: String::new(),
            previous: None,
            next: None,
        };
        let photos = panoramas(&[
            picture("a", Projection::Equirectangular),
            picture("b", Projection::Flat),
        ]);

        assert_eq!(photos.len(), 1);
        assert_eq!(photos[0].url, "a.jpg");
        assert_eq!(photos[0].heading, Some(30.0));
    }
}
