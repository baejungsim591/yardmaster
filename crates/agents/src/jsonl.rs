//! Streaming JSONL reader shared by the adapters.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// Call `parse` with the bytes of every non-blank line in `path`. `parse` returns
/// `false` when the line is not valid JSON for it; those lines are counted and returned.
/// Lines are read as bytes, so invalid UTF-8 in one line never aborts the file.
pub(crate) fn for_each_line(
    path: &Path,
    mut parse: impl FnMut(&[u8]) -> bool,
) -> std::io::Result<u32> {
    let mut reader = BufReader::with_capacity(256 * 1024, File::open(path)?);
    let mut buf = Vec::with_capacity(64 * 1024);
    let mut skipped = 0u32;
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let line = buf.trim_ascii();
        if line.is_empty() {
            continue;
        }
        if !parse(line) {
            skipped = skipped.saturating_add(1);
        }
    }
    Ok(skipped)
}

#[cfg(test)]
mod tests {
    use super::for_each_line;

    #[test]
    fn counts_unparsable_lines_and_skips_blank_ones() {
        let dir = std::env::temp_dir().join(format!("yardmaster-jsonl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        std::fs::write(&path, b"{\"a\":1}\n\n  \nnot json\n\xff\xfe\n{\"a\":2}").unwrap();
        let mut seen = 0;
        let skipped = for_each_line(&path, |line| {
            let ok = serde_json::from_slice::<serde_json::Value>(line).is_ok();
            if ok {
                seen += 1;
            }
            ok
        })
        .unwrap();
        assert_eq!(seen, 2);
        assert_eq!(skipped, 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
