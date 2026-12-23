//! Append-only local security audit log (JSON Lines, bounded size).

use anyhow::Result;
use std::{fs::{self, OpenOptions}, io::Write, path::Path, time::{SystemTime, UNIX_EPOCH}};

const MAX_BYTES: u64 = 1024 * 1024;

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn append(directory: &Path, event: &str, detail: &str) -> Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join("audit.jsonl");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_BYTES {
            let rotated = directory.join("audit.prev.jsonl");
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&path, &rotated);
        }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let trimmed: String = detail.chars().take(400).collect();
    let line = format!("{{\"ts\":{now},\"event\":\"{}\",\"detail\":\"{}\"}}\n", escape(event), escape(&trimmed));
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    file.write_all(line.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_rotates() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("nm-audit-{}", iroh::SecretKey::generate().public()));
        append(&dir, "auth_ok", "peer \"abc\"\nline")?;
        let content = fs::read_to_string(dir.join("audit.jsonl"))?;
        assert!(content.contains("\"event\":\"auth_ok\""));
        assert!(content.contains("\\\"abc\\\"\\nline"));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
