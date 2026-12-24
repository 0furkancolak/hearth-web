/// A non-empty slice of a file.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct ByteRange {
    pub start: u64,
    pub length: u64,
}

impl ByteRange {
    pub fn last(&self) -> u64 {
        self.start + self.length - 1
    }
}

#[derive(Debug, PartialEq)]
pub enum RangeRequest {
    /// The header is malformed, uses another unit or asks for several ranges, so it is ignored.
    Ignored,
    Unsatisfiable,
    Satisfiable(ByteRange),
}

pub fn parse(header: &str, file_length: u64) -> RangeRequest {
    let Some((unit, spec)) = header.split_once('=') else {
        return RangeRequest::Ignored;
    };
    let Some((first, last)) = spec.trim().split_once('-') else {
        return RangeRequest::Ignored;
    };
    if !unit.eq_ignore_ascii_case("bytes") {
        return RangeRequest::Ignored;
    }
    match (first, last) {
        ("", suffix) => {
            parse_position(suffix).map_or(RangeRequest::Ignored, |n| suffix_range(n, file_length))
        }
        (first, "") => {
            parse_position(first).map_or(RangeRequest::Ignored, |n| bounded_range(n, u64::MAX, file_length))
        }
        (first, last) => match (parse_position(first), parse_position(last)) {
            (Some(first), Some(last)) if first <= last => bounded_range(first, last, file_length),
            _ => RangeRequest::Ignored,
        },
    }
}

/// Positions too large for `u64` are valid in HTTP and lie past the end of any file.
fn parse_position(digits: &str) -> Option<u64> {
    let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| digits.parse().unwrap_or(u64::MAX))
}

fn suffix_range(wanted: u64, file_length: u64) -> RangeRequest {
    let length = wanted.min(file_length);
    if length == 0 {
        return RangeRequest::Unsatisfiable;
    }
    RangeRequest::Satisfiable(ByteRange { start: file_length - length, length })
}

fn bounded_range(first: u64, last: u64, file_length: u64) -> RangeRequest {
    if first >= file_length {
        return RangeRequest::Unsatisfiable;
    }
    let last = last.min(file_length - 1);
    RangeRequest::Satisfiable(ByteRange { start: first, length: last - first + 1 })
}

#[cfg(test)]
mod tests;
