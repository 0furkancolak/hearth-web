use async_compression::{
    Level,
    tokio::bufread::{BrotliEncoder, GzipEncoder, ZstdEncoder},
};
use hyper::{HeaderMap, header::ACCEPT_ENCODING};
use tokio::io::{AsyncRead, BufReader};

use crate::body::{self, Body};

/// Below this size the savings do not outweigh the overhead.
const MIN_LENGTH: u64 = 1024;
/// The default of 11 is far too slow for compressing on every request.
const BROTLI_QUALITY: Level = Level::Precise(4);
const COMPRESSIBLE_APPLICATION_TYPES: [&str; 4] =
    ["application/json", "application/javascript", "application/xml", "application/manifest+json"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encoding {
    Brotli,
    Zstd,
    Gzip,
}

/// Most compact first, which decides between equally welcome encodings.
pub const BY_PREFERENCE: [Encoding; 3] = [Encoding::Brotli, Encoding::Zstd, Encoding::Gzip];

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Zstd => "zstd",
            Self::Gzip => "gzip",
        }
    }

    /// What compression tools append to the name of a file.
    pub fn file_extension(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Zstd => "zst",
            Self::Gzip => "gz",
        }
    }

    pub fn compress(self, reader: impl AsyncRead + Send + 'static) -> Body {
        let reader = BufReader::new(reader);
        match self {
            Self::Brotli => body::stream(BrotliEncoder::with_quality(reader, BROTLI_QUALITY)),
            Self::Zstd => body::stream(ZstdEncoder::new(reader)),
            Self::Gzip => body::stream(GzipEncoder::new(reader)),
        }
    }
}

/// Whether responses for such a file depend on `Accept-Encoding`.
pub fn is_worthwhile(content_type: &str, length: u64) -> bool {
    let essence = content_type.split(';').next().unwrap_or_default();
    let is_text = essence.starts_with("text/")
        || essence.ends_with("+xml")
        || essence.ends_with("+json")
        || COMPRESSIBLE_APPLICATION_TYPES.contains(&essence);
    is_text && length >= MIN_LENGTH
}

/// Picks the available encoding the client likes best, or `None` to send the file as it is.
pub fn negotiate(headers: &HeaderMap, available: &[Encoding]) -> Option<Encoding> {
    let accepted = AcceptedEncodings::parse(headers);
    let identity = accepted.explicit_weight("identity").unwrap_or(0.0);
    let mut best = None;
    let mut best_weight = 0.0;
    for &encoding in available {
        let weight = accepted.weight(encoding.name());
        if weight > best_weight && weight >= identity {
            best = Some(encoding);
            best_weight = weight;
        }
    }
    best
}

struct AcceptedEncodings<'a> {
    weights: Vec<(&'a str, f32)>,
}

impl<'a> AcceptedEncodings<'a> {
    fn parse(headers: &'a HeaderMap) -> Self {
        let values = headers.get_all(ACCEPT_ENCODING).iter().filter_map(|value| value.to_str().ok());
        Self { weights: values.flat_map(|value| value.split(',')).filter_map(parse_item).collect() }
    }

    fn weight(&self, name: &str) -> f32 {
        self.explicit_weight(name).or_else(|| self.explicit_weight("*")).unwrap_or(0.0)
    }

    fn explicit_weight(&self, name: &str) -> Option<f32> {
        self.weights.iter().find(|(listed, _)| listed.eq_ignore_ascii_case(name)).map(|(_, weight)| *weight)
    }
}

/// Parses one item such as `gzip;q=0.5`. Items with an invalid weight are ignored.
fn parse_item(item: &str) -> Option<(&str, f32)> {
    let Some((name, parameter)) = item.split_once(';') else {
        return Some((item.trim(), 1.0));
    };
    let (key, value) = parameter.split_once('=')?;
    let weight: f32 = value.trim().parse().ok()?;
    let is_valid = key.trim().eq_ignore_ascii_case("q") && (0.0..=1.0).contains(&weight);
    is_valid.then_some((name.trim(), weight))
}

#[cfg(test)]
mod tests;
