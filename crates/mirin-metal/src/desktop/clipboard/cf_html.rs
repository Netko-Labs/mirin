//! CF_HTML stores UTF-8 byte offsets from the start of the entire clipboard
//! record. Return just the selected fragment to match other platforms.
use super::MAX_TEXT;

pub(super) const EXTRA: usize = 64 * 1024;

pub(super) fn encode(fragment: &str) -> Vec<u8> {
    let header = |start, end, first, last| {
        format!(
            "Version:1.0\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{first:010}\r\nEndFragment:{last:010}\r\n"
        )
    };
    let prefix = "<html><body><!--StartFragment-->";
    let suffix = "<!--EndFragment--></body></html>";
    let start = header(0, 0, 0, 0).len();
    let first = start + prefix.len();
    let last = first + fragment.len();
    let mut record = header(start, last + suffix.len(), first, last);
    record.push_str(prefix);
    record.push_str(fragment);
    record.push_str(suffix);
    record.push('\0');
    record.into_bytes()
}

pub(super) fn decode(record: &[u8]) -> Option<Vec<u8>> {
    let end = record.iter().position(|b| *b == 0).unwrap_or(record.len());
    let data = std::str::from_utf8(&record[..end]).ok()?;
    let mut start = None;
    let mut end = None;
    let mut header = 0;
    for line in data.split_inclusive('\n') {
        header += line.len();
        if header > EXTRA {
            return None;
        }
        let (name, value) = line.split_once(':')?;
        match name {
            "StartFragment" => start = Some(value.trim().parse::<usize>().ok()?),
            "EndFragment" => end = Some(value.trim().parse::<usize>().ok()?),
            _ => {}
        }
        if let (Some(start), Some(end)) = (start, end) {
            if start < header || start >= end || end - start > MAX_TEXT {
                return None;
            }
            return Some(data.get(start..end)?.as_bytes().to_vec());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_offsets_are_in_bytes_and_exclude_the_windows_envelope() {
        let html = "<i>🐈抹茶</i>";
        let record = encode(html);
        assert_eq!(decode(&record).unwrap(), html.as_bytes());
        assert!(decode(&record[..100]).is_none());
        assert!(decode(b"StartFragment:0\nEndFragment:1\n").is_none());
        assert!(decode(b"StartFragment:81\nEndFragment:999999\n").is_none());
        let mut split = record;
        let offset = split
            .windows(14)
            .position(|v| v == b"StartFragment:")
            .unwrap()
            + 14;
        let first = split.windows(3).position(|v| v == b"<i>").unwrap() + 4;
        split[offset..offset + 10].copy_from_slice(format!("{first:010}").as_bytes());
        assert!(decode(&split).is_none());
    }
}
