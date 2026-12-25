use hyper::{HeaderMap, header::ACCEPT_ENCODING};

use super::{BY_PREFERENCE, Encoding, is_worthwhile, negotiate};

fn negotiated(header: &str) -> Option<Encoding> {
    negotiate(&HeaderMap::from_iter([(ACCEPT_ENCODING, header.parse().unwrap())]), &BY_PREFERENCE)
}

#[test]
fn follows_the_weights_of_the_client() {
    let cases = [
        ("gzip", Some(Encoding::Gzip)),
        ("gzip, deflate, br, zstd", Some(Encoding::Brotli)),
        ("br;q=0.5, gzip;q=0.8", Some(Encoding::Gzip)),
        ("GZIP ; Q=0.3", Some(Encoding::Gzip)),
        ("*", Some(Encoding::Brotli)),
        ("br;q=0, *;q=0.1", Some(Encoding::Zstd)),
        ("br;q=0, zstd;q=0, *;q=0.1", Some(Encoding::Gzip)),
        ("gzip, zstd", Some(Encoding::Zstd)),
        ("identity, gzip;q=0.5", None),
        ("identity;q=0.5, gzip", Some(Encoding::Gzip)),
    ];
    for (header, expected) in cases {
        assert_eq!(negotiated(header), expected, "{header:?}");
    }
}

#[test]
fn sends_the_file_as_it_is_when_nothing_fits() {
    assert_eq!(negotiate(&HeaderMap::new(), &BY_PREFERENCE), None);
    for header in
        ["", "identity", "deflate", "gzip;q=0", "*;q=0", "gzip;q=2", "gzip;q=NaN", "gzip;q=x", "gzip;v=1"]
    {
        assert_eq!(negotiated(header), None, "{header:?}");
    }
}

#[test]
fn chooses_among_the_available_encodings() {
    let headers = HeaderMap::from_iter([(ACCEPT_ENCODING, "br, gzip".parse().unwrap())]);
    assert_eq!(negotiate(&headers, &[Encoding::Zstd, Encoding::Gzip]), Some(Encoding::Gzip));
    assert_eq!(negotiate(&headers, &[Encoding::Zstd]), None);
}

#[test]
fn only_text_of_a_useful_size_is_compressed() {
    for text in ["text/html; charset=utf-8", "image/svg+xml", "application/json", "application/ld+json"] {
        assert!(is_worthwhile(text, 1024), "{text}");
        assert!(!is_worthwhile(text, 1023), "{text}");
    }
    for binary in ["image/png", "application/wasm", "application/zip", "application/octet-stream"] {
        assert!(!is_worthwhile(binary, 1_000_000), "{binary}");
    }
}
