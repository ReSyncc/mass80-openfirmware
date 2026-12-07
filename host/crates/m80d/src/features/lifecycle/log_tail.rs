//! The last lines of the log file (`m80d diagnose --log-lines N`, `Diagnosis.log`;
//! `docs/contracts/lifecycle/` README "Log tail bounds", `fixtures/log_tail_cases.json`): at most
//! the last 256 KiB are read (never the whole file); when more exist the first partial line is
//! dropped; lines split on `\n` with a trailing `\r` removed; invalid UTF-8 replaced; each line cut
//! to 2000 bytes at a character boundary; at most N lines (0–500, more is clamped); `truncated`
//! when lines or bytes were left out.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Bytes read from the end of the file at most.
pub const MAX_BYTES: u64 = 256 * 1024;
/// A line is cut to this many bytes.
pub const MAX_LINE_BYTES: usize = 2000;
/// Lines asked for at most (more is clamped).
pub const MAX_LINES: usize = 500;

/// `Diagnosis.log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogTail {
    pub path: String,
    pub exists: bool,
    pub lines: Vec<String>,
    pub truncated: bool,
}

/// At most `n` bytes of `s`, cut at a character boundary.
pub fn cut_utf8(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The tail of `data`, the last bytes of a file whose earlier bytes were left out when `cut`.
pub fn tail_of(data: &[u8], cut: bool, n: usize) -> (Vec<String>, bool) {
    let n = n.min(MAX_LINES);
    let mut truncated = cut;
    let chunk = if cut {
        match data.iter().position(|b| *b == b'\n') {
            Some(i) => &data[i + 1..],
            None => &data[data.len()..],
        }
    } else {
        data
    };
    let text = String::from_utf8_lossy(chunk);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.len() > n {
        truncated = true;
        lines.drain(..lines.len() - n);
    }
    let lines = lines
        .into_iter()
        .map(|l| cut_utf8(l.strip_suffix('\r').unwrap_or(l), MAX_LINE_BYTES).to_owned())
        .collect();
    (lines, truncated)
}

/// The last `n` lines of the file at `path`; `exists` false (and no lines) when it cannot be read.
pub fn tail(path: &Path, n: usize) -> LogTail {
    let read = || -> std::io::Result<(Vec<u8>, bool)> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        let cut = len > MAX_BYTES;
        if cut {
            f.seek(SeekFrom::Start(len - MAX_BYTES))?;
        }
        let mut data = Vec::with_capacity(len.min(MAX_BYTES) as usize);
        f.take(MAX_BYTES).read_to_end(&mut data)?;
        Ok((data, cut))
    };
    match read() {
        Ok((data, cut)) => {
            let (lines, truncated) = tail_of(&data, cut, n);
            LogTail {
                path: path.display().to_string(),
                exists: true,
                lines,
                truncated,
            }
        }
        Err(_) => LogTail {
            path: path.display().to_string(),
            exists: false,
            lines: vec![],
            truncated: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_at_char_boundary() {
        assert_eq!(cut_utf8("ééé", 5), "éé");
        assert_eq!(cut_utf8("ééé", 4), "éé");
        assert_eq!(cut_utf8("abc", 9), "abc");
    }

    #[test]
    fn invalid_utf8_is_replaced_and_missing_file_reported() {
        let (lines, t) = tail_of(b"a\xffb\nc\n", false, 10);
        assert_eq!(lines, ["a\u{fffd}b", "c"]);
        assert!(!t);
        let t = tempfile::tempdir().unwrap();
        let missing = tail(&t.path().join("none.log"), 5);
        assert!(!missing.exists && missing.lines.is_empty() && !missing.truncated);
    }
}
