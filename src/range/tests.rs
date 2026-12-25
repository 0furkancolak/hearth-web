use super::{ByteRange, RangeRequest, parse};

const FILE_LENGTH: u64 = 10;

fn satisfiable(start: u64, length: u64) -> RangeRequest {
    RangeRequest::Satisfiable(ByteRange { start, length })
}

#[test]
fn parses_single_ranges() {
    assert_eq!(parse("bytes=0-3", FILE_LENGTH), satisfiable(0, 4));
    assert_eq!(parse("bytes=9-9", FILE_LENGTH), satisfiable(9, 1));
    assert_eq!(parse("bytes=4-", FILE_LENGTH), satisfiable(4, 6));
    assert_eq!(parse("bytes=-3", FILE_LENGTH), satisfiable(7, 3));
}

#[test]
fn clamps_ranges_to_the_file() {
    assert_eq!(parse("bytes=5-99999999999999999999999", FILE_LENGTH), satisfiable(5, 5));
    assert_eq!(parse("bytes=-99", FILE_LENGTH), satisfiable(0, 10));
}

#[test]
fn reports_unsatisfiable_ranges() {
    for (header, length) in [("bytes=10-", 10), ("bytes=-0", 10), ("bytes=0-", 0), ("bytes=-5", 0)] {
        assert_eq!(parse(header, length), RangeRequest::Unsatisfiable, "{header} of {length}");
    }
}

#[test]
fn ignores_malformed_and_multiple_ranges() {
    for header in [
        "",
        "bytes",
        "bytes=",
        "bytes=-",
        "bytes=a-b",
        "bytes=5-2",
        "bytes=+1-2",
        "bytes=0-1,3-4",
        "items=0-1",
    ] {
        assert_eq!(parse(header, FILE_LENGTH), RangeRequest::Ignored, "{header:?}");
    }
}
