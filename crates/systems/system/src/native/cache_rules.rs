//! The rules of HTTP caching (RFC 9111) for the cache of one user: which answers the network keeps, how long each is
//! given again, what the server is asked once it is stale. It reads headers and times; it neither asks the network nor
//! stores anything. Written here because the crate of these rules, `http-cache-semantics`, keeps no answer to a range
//! request (<https://github.com/kornelski/rusty-http-cache-semantics>), which is how COPC, `PMTiles` and COG files are
//! read.
//!
//! An answer without an explicit lifetime gets one by the usual heuristic: a tenth of the time since its last change
//! (`Last-Modified`), a week at most; an hour when the server gives no date, as many tile servers do. Past its
//! lifetime an answer is given for as long again, a day at most, while it is asked again (`stale-while-revalidate`
//! replaces that time when the server says it), which goes beyond the RFC: it gives a stale answer only when the client
//! or the server allows it (<https://www.rfc-editor.org/rfc/rfc9111#section-4.2.4>), and the map, its client, allows it
//! because a tile a little old is better than a hole. A server that says `no-cache` or `must-revalidate` is always
//! asked first.

use ureq::http::HeaderMap;
use ureq::http::header::{AGE, CACHE_CONTROL, DATE, ETAG, EXPIRES, HeaderName, LAST_MODIFIED, VARY};

/// The lifetime of an answer that says nothing of its age: long enough for a map moved back and forth over the same
/// tiles in a session, short enough for the next day's data
const UNDATED_LIFETIME_SECS: u64 = 3600;
/// The longest lifetime guessed from `Last-Modified`: a tile ten years old may still change
const GUESSED_LIFETIME_MAX_SECS: u64 = 7 * 86400;
/// The longest an answer past its lifetime is given while it is asked again, unless its server says otherwise
const STALE_MAX_SECS: u64 = 86400;
/// The number of seconds that stands for one too large to be read (RFC 9111, 1.2.2)
const LARGEST_SECS: u64 = 1 << 31;
/// Ends the bytes of an entry: what does not end so was not written by this version, and is not read
const MARK: &[u8; 8] = b"isard/2\n";
/// The numbers of a record in an entry: its five values, then the lengths of its four texts, 8 bytes each
const NUMBERS_BYTES: usize = 9 * 8;

/// What may be done with an answer that was kept
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// Give it
    Fresh,
    /// Give it, and ask the server again meanwhile
    StaleWhileRevalidate,
    /// Ask the server first
    Expired,
}

/// What is known of an answer that is kept, written after its body
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The hash of the URL that gave the answer, where the redirects led
    pub url_hash: u64,
    /// When its server made or last confirmed it, in seconds since 1970 on this machine's clock
    pub confirmed_at: u64,
    /// How long after that it is fresh
    pub lifetime_secs: u64,
    /// How long after its lifetime it is still given while the server is asked again
    pub stale_secs: u64,
    /// Never given past its lifetime without its server's word, even when the server does not answer
    pub must_revalidate: bool,
    /// Its `Cache-Control`, which stands when the server confirms it without repeating it
    pub cache_control: Option<String>,
    /// The version of the file, as its server names it
    pub etag: Option<String>,
    /// When the file last changed, as its server dates it
    pub last_modified: Option<String>,
    /// The `User-Agent` it was given to, when the server says that its answers vary with it
    pub user_agent: Option<String>,
}

impl Record {
    /// The record of an answer of the URL of hash `url_hash` whose headers are `headers`, asked at `asked_at` by
    /// `user_agent` and received at `now` (seconds since 1970); None when it must not be kept. `confirmed`: the record
    /// this answer confirms (a 304), whose headers stand where the new ones say nothing
    pub fn new(
        headers: &HeaderMap,
        user_agent: &str,
        url_hash: u64,
        asked_at: u64,
        now: u64,
        confirmed: Option<&Self>,
    ) -> Option<Self> {
        let cache_control = whole_list(headers, &CACHE_CONTROL).or_else(|| confirmed?.cache_control.clone());
        let directives = Directives::read(cache_control.as_deref().unwrap_or_default());
        let varies_with = |name: &str| list(headers, &VARY).any(|header| header.eq_ignore_ascii_case(name));

        if directives.has("no-store") || varies_with("*") {
            return None;
        }

        let etag = text(headers, &ETAG).or_else(|| confirmed?.etag.clone());
        let last_modified = text(headers, &LAST_MODIFIED).or_else(|| confirmed?.last_modified.clone());
        let user_agent = if varies_with("user-agent") {
            Some(user_agent.to_owned())
        } else {
            confirmed
                .filter(|_| !headers.contains_key(VARY))
                .and_then(|record| record.user_agent.clone())
        };

        // The answer's age (RFC 9111, 4.2.3): what the caches on its way say, or the time since its server dated it
        let date = text(headers, &DATE).and_then(|date| seconds_of_date(&date));
        let age_header = text(headers, &AGE).map_or(0, |age| seconds(&age));
        let age = (age_header + now.saturating_sub(asked_at)).max(now.saturating_sub(date.unwrap_or(now)));

        let must_revalidate = directives.has("no-cache") || directives.has("must-revalidate");
        let lifetime_secs = if directives.has("no-cache") {
            0
        } else if let Some(max_age) = directives.seconds("max-age") {
            max_age
        } else if let Some(expires) = text(headers, &EXPIRES) {
            // A date that cannot be read, as the `0` many servers send, is in the past
            seconds_of_date(&expires).map_or(0, |expires| expires.saturating_sub(date.unwrap_or(now)))
        } else if let Some(confirmed) = confirmed
            && !headers.contains_key(CACHE_CONTROL)
        {
            // From an `Expires` too, which a server that renews it repeats
            confirmed.lifetime_secs
        } else {
            guessed_lifetime(last_modified.as_deref(), date.unwrap_or(now))
        };
        let stale_secs = if must_revalidate {
            0
        } else {
            directives
                .seconds("stale-while-revalidate")
                .unwrap_or(lifetime_secs.min(STALE_MAX_SECS))
        };

        Some(Self {
            url_hash,
            confirmed_at: now.saturating_sub(age),
            lifetime_secs,
            stale_secs,
            must_revalidate,
            cache_control,
            etag,
            last_modified,
            user_agent,
        })
    }

    /// Shortens the record of an answer reached through `redirects` to what they allow
    pub fn limited_to(mut self, redirects: Redirects) -> Self {
        let left = redirects.fresh_until.saturating_sub(self.confirmed_at);

        if left < self.lifetime_secs {
            self.lifetime_secs = left;
            self.stale_secs = self.stale_secs.min(left);
        }
        if redirects.must_revalidate {
            self.stale_secs = 0;
            self.must_revalidate = true;
        }

        self
    }

    /// What may be done with the answer at `now` (seconds since 1970). One dated after `now`, by a clock since set
    /// back, is expired
    pub fn freshness(&self, now: u64) -> Freshness {
        match now.checked_sub(self.confirmed_at) {
            Some(age) if age < self.lifetime_secs => Freshness::Fresh,
            Some(age) if age < self.lifetime_secs.saturating_add(self.stale_secs) => Freshness::StaleWhileRevalidate,
            _ => Freshness::Expired,
        }
    }

    /// Whether its server is asked each time
    pub const fn is_always_expired(&self) -> bool {
        self.lifetime_secs == 0 && self.stale_secs == 0
    }

    /// Whether it says the same as `before`, but for when its server confirmed it
    pub fn differs_only_by_date(&self, before: &Self) -> bool {
        let dated_as_before = Self {
            confirmed_at: before.confirmed_at,
            ..self.clone()
        };

        dated_as_before == *before
    }

    /// What tells one version of the file from another
    pub fn version(&self) -> Option<&str> {
        self.etag.as_deref().or(self.last_modified.as_deref())
    }

    /// Makes the bytes of an entry from its answer's body: the body, the record's texts, its numbers, the mark. The
    /// record is last so that taking it off a body does not move the body
    pub fn append_to(&self, entry: &mut Vec<u8>) {
        let texts = [&self.cache_control, &self.etag, &self.last_modified, &self.user_agent]
            .map(|text| text.as_deref().unwrap_or_default());

        for text in texts {
            entry.extend_from_slice(text.as_bytes());
        }
        for number in [
            self.confirmed_at,
            self.lifetime_secs,
            self.stale_secs,
            u64::from(self.must_revalidate),
            self.url_hash,
        ]
        .into_iter()
        .chain(texts.map(|text| text.len() as u64))
        {
            entry.extend_from_slice(&number.to_le_bytes());
        }
        entry.extend_from_slice(MARK);
    }

    /// Takes the record off the end of `entry`, whose body is left; None when these are not the bytes of an entry
    pub fn take_from(entry: &mut Vec<u8>) -> Option<Self> {
        let (rest, numbers) = entry.strip_suffix(MARK)?.split_last_chunk::<NUMBERS_BYTES>()?;
        let number = |n: usize| numbers.as_chunks::<8>().0.get(n).copied().map(u64::from_le_bytes);
        let (rest, user_agent) = take_text(rest, number(8)?)?;
        let (rest, last_modified) = take_text(rest, number(7)?)?;
        let (rest, etag) = take_text(rest, number(6)?)?;
        let (body, cache_control) = take_text(rest, number(5)?)?;
        let record = Self {
            confirmed_at: number(0)?,
            lifetime_secs: number(1)?,
            stale_secs: number(2)?,
            must_revalidate: number(3)? != 0,
            url_hash: number(4)?,
            cache_control,
            etag,
            last_modified,
            user_agent,
        };
        let body_bytes = body.len();

        entry.truncate(body_bytes);

        Some(record)
    }
}

/// What the redirects followed to an answer allow: it is kept under the URL first asked, which may lead elsewhere since
#[derive(Clone, Copy, Debug)]
pub struct Redirects {
    /// When the first of them must be asked again, in seconds since 1970
    fresh_until: u64,
    /// One of them is never followed again without its server's word
    must_revalidate: bool,
}

impl Redirects {
    /// None followed
    pub const NONE: Self = Self {
        fresh_until: u64::MAX,
        must_revalidate: false,
    };

    /// With one more, of status `status`. A temporary one (302, 303, 307) without a lifetime gets none by the
    /// heuristic (RFC 9110, 15.1)
    pub fn with(self, status: u16, headers: &HeaderMap, asked_at: u64, now: u64) -> Self {
        let Some(record) = Record::new(headers, "", 0, asked_at, now, None) else {
            return Self {
                fresh_until: 0,
                must_revalidate: true,
            };
        };
        let has_lifetime = matches!(status, 301 | 308)
            || headers.contains_key(EXPIRES)
            || Directives::read(record.cache_control.as_deref().unwrap_or_default()).has("max-age");
        let fresh_until = if has_lifetime {
            record.confirmed_at + record.lifetime_secs
        } else {
            0
        };

        Self {
            fresh_until: self.fresh_until.min(fresh_until),
            must_revalidate: self.must_revalidate || record.must_revalidate,
        }
    }
}

/// Takes the text of `length` bytes off the end of `bytes`: what is before it, and the text, None when empty
fn take_text(bytes: &[u8], length: u64) -> Option<(&[u8], Option<String>)> {
    let start = bytes.len().checked_sub(usize::try_from(length).ok()?)?;
    let (rest, text) = bytes.split_at(start);
    let text = std::str::from_utf8(text).ok()?;

    Some((rest, (!text.is_empty()).then(|| text.to_owned())))
}

/// The lifetime of an answer whose server gives none, dated `date`
fn guessed_lifetime(last_modified: Option<&str>, date: u64) -> u64 {
    last_modified
        .and_then(seconds_of_date)
        .map_or(UNDATED_LIFETIME_SECS, |changed| {
            (date.saturating_sub(changed) / 10).min(GUESSED_LIFETIME_MAX_SECS)
        })
}

/// The directives of `Cache-Control`: their names, and their values
struct Directives<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Directives<'a> {
    fn read(cache_control: &'a str) -> Self {
        Self(
            cache_control
                .split(',')
                .map(str::trim)
                .map(|directive| directive.split_once('=').unwrap_or((directive, "")))
                .collect(),
        )
    }

    fn value(&self, name: &str) -> Option<&'a str> {
        self.0
            .iter()
            .find(|(directive, _)| directive.trim().eq_ignore_ascii_case(name))
            .map(|(_, value)| *value)
    }

    fn has(&self, name: &str) -> bool {
        self.value(name).is_some()
    }

    fn seconds(&self, name: &str) -> Option<u64> {
        self.value(name).map(seconds)
    }
}

/// The elements of a header that is a list, however many times the header is repeated
fn list<'a>(headers: &'a HeaderMap, name: &HeaderName) -> impl Iterator<Item = &'a str> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
}

/// A header that is a list, its repetitions joined; None when it is not there
fn whole_list(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .contains_key(name)
        .then(|| list(headers, name).collect::<Vec<_>>().join(", "))
}

/// A header's value, when it is text
fn text(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers.get(name)?.to_str().ok().map(str::to_owned)
}

/// A number of seconds in a header: 0, which makes an answer stale, when it cannot be read
fn seconds(value: &str) -> u64 {
    let digits = value.trim().trim_matches('"');

    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }

    digits.parse().map_or(LARGEST_SECS, |secs: u64| secs.min(LARGEST_SECS))
}

/// The seconds since 1970 of an HTTP date in any of its three formats (RFC 9110, 5.6.7): `Sun, 06 Nov 1994 08:49:37
/// GMT`, and the obsolete `Sunday, 06-Nov-94 08:49:37 GMT` and `Sun Nov  6 08:49:37 1994`. None before 1970.
/// The count of the days is also in `isard_map::time::dates`, which this crate, below it, cannot depend on
fn seconds_of_date(date: &str) -> Option<u64> {
    /// Days from 1 March of the year 0 to 1 January 1970
    const DAYS_TO_1970: u64 = 719_468;
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];

    let parts: Vec<&str> = date.split([' ', ',', '-']).filter(|part| !part.is_empty()).collect();
    let ([_, day, month, year, time, "GMT"] | [_, month, day, time, year]) = parts[..] else {
        return None;
    };
    let day: u64 = day.parse().ok().filter(|day| (1..=31).contains(day))?;
    let month = MONTHS.iter().position(|name| *name == month)? as u64 + 1;
    let year = match (year.len(), year.parse::<u64>().ok()?) {
        (2, year) if year < 70 => 2000 + year,
        (2, year) => 1900 + year,
        (4, year) if year >= 1970 => year,
        _ => return None,
    };
    let mut clock = time.split(':').map(|part| part.parse::<u64>().ok());
    let (hours, minutes, secs) = (clock.next()??, clock.next()??, clock.next()??);

    if hours > 23 || minutes > 59 || secs > 60 {
        return None;
    }

    // Days since 1970, the year counted from March so that the leap day is its last
    let (year, month_from_march) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let leap_days = year / 4 - year / 100 + year / 400;
    let days = 365 * year + leap_days + (153 * month_from_march + 2) / 5 + day - 1;

    Some((days - DAYS_TO_1970) * 86400 + hours * 3600 + minutes * 60 + secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::http::HeaderValue;

    /// 6 November 1994, 08:49:37, the date RFC 9110 gives as an example
    const NOW: u64 = 784_111_777;

    fn headers(lines: &[(&'static str, &'static str)]) -> HeaderMap {
        lines
            .iter()
            .map(|(name, value)| (HeaderName::from_static(name), HeaderValue::from_static(value)))
            .collect()
    }

    fn record(lines: &[(&'static str, &'static str)]) -> Option<Record> {
        Record::new(&headers(lines), "isard-test", 7, NOW, NOW, None)
    }

    #[test]
    fn a_date_is_read_in_the_three_formats_of_http() {
        // RFC 9110, 5.6.7
        assert_eq!(seconds_of_date("Sun, 06 Nov 1994 08:49:37 GMT"), Some(NOW));
        assert_eq!(seconds_of_date("Sunday, 06-Nov-94 08:49:37 GMT"), Some(NOW));
        assert_eq!(seconds_of_date("Sun Nov  6 08:49:37 1994"), Some(NOW));

        assert_eq!(seconds_of_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(seconds_of_date("Thu, 29 Feb 2024 12:00:00 GMT"), Some(1_709_208_000));
        assert_eq!(seconds_of_date("Fri, 01 Mar 2024 00:00:00 GMT"), Some(1_709_251_200));

        for unreadable in [
            "",
            "0",
            "-1",
            "Sun, 06 Nov 1994",
            "Sun, 00 Nov 1994 08:49:37 GMT",
            "Sun, 06 Nov 1994 25:00:00 GMT",
        ] {
            assert_eq!(seconds_of_date(unreadable), None, "{unreadable}");
        }
    }

    #[test]
    fn a_lifetime_comes_from_max_age_then_expires_then_the_heuristic() {
        const DATE: (&str, &str) = ("date", "Sun, 06 Nov 1994 08:49:37 GMT");
        const EXPIRES: (&str, &str) = ("expires", "Sun, 06 Nov 1994 08:50:37 GMT");

        let cases: [(&[(&str, &str)], u64); 11] = [
            // RFC 9111, 5.2.2.1 and 5.2.2.10: `max-age` before `Expires`, `s-maxage` for shared caches only
            (
                &[("cache-control", "public, Max-Age=10, s-maxage=20"), DATE, EXPIRES],
                10,
            ),
            (&[("cache-control", "max-age=\"10\"")], 10),
            // 4.2.1: an invalid lifetime is a stale one; 1.2.2: a huge one is the largest known
            (&[("cache-control", "max-age=ten")], 0),
            (&[("cache-control", "max-age=99999999999999999999999")], LARGEST_SECS),
            // 5.3
            (&[DATE, EXPIRES], 60),
            (&[("expires", "0")], 0),
            // 5.2.2.4
            (&[("cache-control", "no-cache, max-age=10")], 0),
            // 4.2.2: a tenth of the time since the last change: ten hours, then years
            (&[DATE, ("last-modified", "Sat, 05 Nov 1994 22:49:37 GMT")], 3600),
            (
                &[DATE, ("last-modified", "Mon, 05 Nov 1984 08:49:37 GMT")],
                GUESSED_LIFETIME_MAX_SECS,
            ),
            (&[], UNDATED_LIFETIME_SECS),
            (&[("cache-control", "public")], UNDATED_LIFETIME_SECS),
        ];

        for (lines, lifetime) in cases {
            assert_eq!(record(lines).expect("kept").lifetime_secs, lifetime, "{lines:?}");
        }
    }

    #[test]
    fn no_store_and_vary_on_anything_are_not_kept() {
        // RFC 9111, 5.2.2.5 and 4.1
        assert_eq!(record(&[("cache-control", "max-age=60, No-Store")]), None);
        assert_eq!(record(&[("vary", "accept, *")]), None);

        let varies = record(&[("vary", "Accept-Encoding, User-Agent")]).expect("kept");

        assert_eq!(varies.user_agent.as_deref(), Some("isard-test"));
    }

    #[test]
    fn an_answer_ages_on_its_way_and_while_it_is_asked() {
        // RFC 9111, 4.2.3: the header's age and the time the answer took, or the time since its date if more
        let aged = headers(&[("age", "30"), ("cache-control", "max-age=60")]);
        let dated = headers(&[("age", "30"), ("date", "Sun, 06 Nov 1994 08:48:37 GMT")]);
        let confirmed_at = |headers| {
            Record::new(headers, "", 7, NOW - 5, NOW, None)
                .expect("kept")
                .confirmed_at
        };

        assert_eq!(confirmed_at(&aged), NOW - 35);
        assert_eq!(confirmed_at(&dated), NOW - 60);
    }

    #[test]
    fn an_answer_is_fresh_then_given_while_it_is_asked_again_then_expired() {
        let states = |cache_control: &'static str| {
            let record = record(&[("cache-control", cache_control)]).expect("kept");

            [59, 60, 119, 120].map(|age| record.freshness(NOW + age))
        };
        let (fresh, stale, expired) = (Freshness::Fresh, Freshness::StaleWhileRevalidate, Freshness::Expired);

        assert_eq!(states("max-age=60"), [fresh, stale, stale, expired]);
        assert_eq!(
            states("max-age=60, stale-while-revalidate=1"),
            [fresh, stale, expired, expired]
        );
        assert_eq!(
            states("max-age=60, must-revalidate"),
            [fresh, expired, expired, expired]
        );

        let record = record(&[]).expect("kept");

        assert_eq!(record.freshness(NOW - 1), expired, "the clock set back");
    }

    #[test]
    fn a_304_renews_an_answer_with_the_headers_it_repeats() {
        // RFC 9111, 3.2 and 4.3.4
        let kept = record(&[("cache-control", "max-age=60, must-revalidate"), ("etag", "\"1\"")]).expect("kept");
        let renewed = |lines: &[(&'static str, &'static str)]| {
            Record::new(&headers(lines), "", 7, NOW + 100, NOW + 100, Some(&kept))
        };

        assert_eq!(
            renewed(&[]),
            Some(Record {
                confirmed_at: NOW + 100,
                ..kept.clone()
            })
        );

        let longer = renewed(&[("cache-control", "max-age=90"), ("etag", "\"2\"")]).expect("kept");

        assert_eq!((longer.lifetime_secs, longer.etag.as_deref()), (90, Some("\"2\"")));
        assert!(!longer.must_revalidate);
        assert_eq!(renewed(&[("cache-control", "no-store")]), None);
    }

    #[test]
    fn a_304_updates_each_header_apart() {
        // RFC 9111, 3.2: a new `Expires` leaves `Cache-Control` as it was
        let renewed = |cache_control| {
            let kept = record(&[
                ("cache-control", cache_control),
                ("expires", "Sun, 06 Nov 1994 08:50:37 GMT"),
            ])
            .expect("kept");
            let expires = headers(&[("expires", "Sun, 06 Nov 1994 08:51:17 GMT")]);
            let renewed = Record::new(&expires, "", 7, NOW, NOW, Some(&kept)).expect("kept");

            (renewed.lifetime_secs, renewed.stale_secs, renewed.must_revalidate)
        };

        assert_eq!(renewed("must-revalidate"), (100, 0, true));
        assert_eq!(renewed("no-cache"), (0, 0, true));
        assert_eq!(renewed("max-age=10, stale-while-revalidate=5"), (10, 5, false));
        assert_eq!(renewed("public"), (100, 100, false));
    }

    #[test]
    fn an_answer_lives_no_longer_than_the_shortest_of_its_redirects() {
        let limited = |redirects: &[(u16, &[(&'static str, &'static str)])]| {
            let redirects = redirects.iter().fold(Redirects::NONE, |redirects, (status, lines)| {
                redirects.with(*status, &headers(lines), NOW, NOW)
            });
            let record = record(&[("cache-control", "max-age=600")])
                .expect("kept")
                .limited_to(redirects);

            (record.lifetime_secs, record.stale_secs, record.must_revalidate)
        };

        assert_eq!(limited(&[]), (600, 600, false));
        assert_eq!(limited(&[(301, &[])]), (600, 600, false));
        assert_eq!(limited(&[(302, &[])]), (0, 0, false));
        assert_eq!(
            limited(&[(301, &[]), (302, &[("cache-control", "max-age=60")])]),
            (60, 60, false)
        );
        assert_eq!(
            limited(&[(302, &[("cache-control", "no-store")]), (301, &[])]),
            (0, 0, true)
        );
    }

    #[test]
    fn an_entry_gives_back_its_body_and_its_record() {
        let mut full = record(&[
            ("cache-control", "max-age=60, must-revalidate"),
            ("etag", "W/\"a b\""),
            ("last-modified", "Sat, 05 Nov 1994 22:49:37 GMT"),
            ("vary", "user-agent"),
        ])
        .expect("kept");

        for body in [&b"\x1a\x02tile"[..], b""] {
            let mut entry = body.to_vec();

            full.append_to(&mut entry);
            assert_eq!(Record::take_from(&mut entry), Some(full.clone()));
            assert_eq!(entry, body);
            full.must_revalidate = false;
        }

        for not_an_entry in [
            b"".to_vec(),
            b"\x1a\x02tile".to_vec(),
            [&[0xff; NUMBERS_BYTES][..], MARK].concat(),
        ] {
            assert_eq!(Record::take_from(&mut not_an_entry.clone()), None);
        }
    }
}
