//! The local monitor and the address-free copy share a bounded series format.
//! No free-form labels or adapter responses cross the playback boundary.
use obdium::live_history::{MAX_LIVE_HISTORY_SAMPLES_PER_SERIES, MAX_LIVE_HISTORY_SERIES};
use serde::de::{value::MapAccessDeserializer, Error, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::marker::PhantomData;

pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
pub(super) const SCHEMA: &str = "obdium.monitor.v1";
pub(super) const SHARED_SCHEMA: &str = "obdium.monitor.share.v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document<'a> {
    pub schema: &'a str,
    pub origin: &'a str,
    pub selected_utc: &'a str,
    pub scope: &'a str,
    pub completed_reads_in_run: u64,
    #[serde(deserialize_with = "bounded::<_, _, MAX_LIVE_HISTORY_SERIES>")]
    pub series: Vec<Series>,
}

/// A separate schema prevents accidental addition of selection timestamps
/// or whole-session metadata to a copy prepared for sharing.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SharedDocument<'a> {
    pub schema: &'a str,
    pub origin: &'a str,
    pub scope: &'a str,
    #[serde(deserialize_with = "bounded::<_, _, MAX_LIVE_HISTORY_SERIES>")]
    pub series: Vec<Series>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Series {
    pub pid: String,
    pub ecu: String,
    pub unit: String,
    pub target_period_s: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last_read_age_ns: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last_read_latency_ns: Option<u64>,
    pub latest_status: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_LIVE_HISTORY_SAMPLES_PER_SERIES>")]
    pub samples: Vec<Sample>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    pub age_ns: u64,
    #[serde(deserialize_with = "measurement")]
    pub value: f32,
    pub gap_after: bool,
}

// Check the original JSON number. Converting a very small non-zero token
// through f64 first can already have silently turned it into an observed zero.
fn measurement<'de, D: Deserializer<'de>>(input: D) -> Result<f32, D::Error> {
    let raw = <&serde_json::value::RawValue>::deserialize(input)?.get();
    let invalid = || D::Error::custom("invalid monitor value");
    if raw.len() > 48 {
        return Err(invalid());
    }
    let value = raw.parse::<f32>().map_err(|_| invalid())?;
    if !value.is_finite()
        || (value == 0.0
            && raw
                .bytes()
                .take_while(|c| !matches!(c, b'e' | b'E'))
                .any(|c| matches!(c, b'1'..=b'9')))
    {
        return Err(invalid());
    }
    Ok(value)
}

// A derived struct also accepts a positional JSON array. Require the
// published field names at every level so reordering cannot change meaning.
pub(super) struct Object<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a named monitor object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        input.deserialize_map(Fields(PhantomData))
    }
}

fn bounded<'de, D, T, const N: usize>(input: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Entries<T, const N: usize>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Entries<T, N> {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a monitor array of up to {N} items")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut rows = Vec::new();
            while let Some(Object(row)) = seq.next_element()? {
                if rows.len() == N {
                    return Err(A::Error::invalid_length(N + 1, &self));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }

    input.deserialize_seq(Entries::<T, N>(PhantomData))
}
