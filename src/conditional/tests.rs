use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyper::{
    HeaderMap,
    header::{HeaderName, IF_MATCH, IF_MODIFIED_SINCE, IF_NONE_MATCH, IF_RANGE, IF_UNMODIFIED_SINCE},
};

use super::Validators;

const SAME_DATE: &str = "Sun, 09 Sep 2001 01:46:40 GMT";
const EARLIER_DATE: &str = "Sun, 09 Sep 2001 01:46:39 GMT";

fn modified() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(1_000_000_000_500)
}

fn validators() -> Validators {
    Validators::new(modified(), 5)
}

fn headers(entries: &[(HeaderName, &str)]) -> HeaderMap {
    entries.iter().map(|(name, value)| (name.clone(), value.parse().unwrap())).collect()
}

#[test]
fn etag_changes_with_time_and_length() {
    // Windows counts file times in steps of 100 nanoseconds.
    let smallest_step = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
    let original = validators().etag;
    assert_ne!(original, Validators::new(modified() + smallest_step, 5).etag);
    assert_ne!(original, Validators::new(modified(), 6).etag);
}

#[test]
fn if_none_match_accepts_lists_weak_tags_and_wildcard() {
    let etag = validators().etag;
    for value in [etag.clone(), format!("\"other\", {etag}"), format!("W/{etag}"), "*".to_owned()] {
        assert!(validators().is_not_modified(&headers(&[(IF_NONE_MATCH, &value)])), "{value}");
    }
    assert!(!validators().is_not_modified(&headers(&[(IF_NONE_MATCH, "\"other\"")])));
}

#[test]
fn if_none_match_overrides_if_modified_since() {
    let request = headers(&[(IF_NONE_MATCH, "\"other\""), (IF_MODIFIED_SINCE, SAME_DATE)]);
    assert!(!validators().is_not_modified(&request));
}

#[test]
fn if_modified_since_compares_whole_seconds() {
    assert!(validators().is_not_modified(&headers(&[(IF_MODIFIED_SINCE, SAME_DATE)])));
    assert!(!validators().is_not_modified(&headers(&[(IF_MODIFIED_SINCE, EARLIER_DATE)])));
    assert!(!validators().is_not_modified(&headers(&[(IF_MODIFIED_SINCE, "yesterday")])));
}

#[test]
fn if_match_needs_a_strong_tag_of_this_version() {
    let etag = validators().etag;
    for current in [etag.clone(), format!("\"other\", {etag}"), "*".to_owned()] {
        assert!(!validators().is_precondition_failed(&headers(&[(IF_MATCH, &current)])), "{current}");
    }
    for stale in [format!("W/{etag}"), "\"other\"".to_owned()] {
        assert!(validators().is_precondition_failed(&headers(&[(IF_MATCH, &stale)])), "{stale}");
    }
    let compressed = validators().for_encoding("gzip");
    assert!(compressed.is_precondition_failed(&headers(&[(IF_MATCH, &compressed.etag)])));
}

#[test]
fn if_unmodified_since_is_overridden_by_if_match() {
    let is_failed = |entries: &[_]| validators().is_precondition_failed(&headers(entries));
    assert!(!is_failed(&[(IF_UNMODIFIED_SINCE, SAME_DATE)]));
    assert!(is_failed(&[(IF_UNMODIFIED_SINCE, EARLIER_DATE)]));
    assert!(!is_failed(&[(IF_UNMODIFIED_SINCE, "yesterday")]));
    assert!(!is_failed(&[(IF_MATCH, "*"), (IF_UNMODIFIED_SINCE, EARLIER_DATE)]));
}

#[test]
fn if_range_requires_an_exact_validator() {
    let etag = validators().etag;
    assert!(validators().allows_range(&HeaderMap::new()));
    assert!(validators().allows_range(&headers(&[(IF_RANGE, &etag)])));
    assert!(validators().allows_range(&headers(&[(IF_RANGE, SAME_DATE)])));
    for stale in [format!("W/{etag}"), "\"other\"".to_owned(), EARLIER_DATE.to_owned()] {
        assert!(!validators().allows_range(&headers(&[(IF_RANGE, &stale)])), "{stale}");
    }
}

#[test]
fn times_outside_http_dates_have_no_last_modified() {
    let before_epoch = UNIX_EPOCH - Duration::from_secs(1);
    let year_10000 = UNIX_EPOCH + Duration::from_secs(253_402_300_800);
    assert!(Validators::new(before_epoch, 1).last_modified.is_none());
    assert!(Validators::new(year_10000, 1).last_modified.is_none());
}
