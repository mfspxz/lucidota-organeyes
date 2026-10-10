//! Append-only, hash-chained finding log.
//!
//! Every recorded finding links to the previous entry's hash, so the log is
//! tamper-evident: any edit or deletion breaks the chain. SHA-256 via the
//! `sha2` crate — no hand-rolled crypto, ever.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// One entry in the finding log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    /// UTC ISO-8601 timestamp, set at append time.
    pub ts_utc: String,
    pub actor: String,
    pub text: String,
    pub prev_hash: String,
    pub hash: String,
}

impl LogEntry {
    fn compute_hash(seq: u64, ts_utc: &str, actor: &str, text: &str, prev_hash: &str) -> String {
        let mut h = Sha256::new();
        h.update(prev_hash.as_bytes());
        h.update(seq.to_be_bytes());
        h.update(ts_utc.as_bytes());
        h.update(actor.as_bytes());
        h.update(text.as_bytes());
        hex_encode(&h.finalize())
    }

    fn new(seq: u64, ts_utc: String, actor: String, text: String, prev_hash: String) -> Self {
        let hash = Self::compute_hash(seq, &ts_utc, &actor, &text, &prev_hash);
        LogEntry {
            seq,
            ts_utc,
            actor,
            text,
            prev_hash,
            hash,
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn utc_now_iso() -> Result<String> {
    // std-only UTC clock: read /proc? No — use SystemTime and format manually.
    // We avoid the `time`/`chrono` crates to keep the dependency tree minimal.
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock before epoch")?
        .as_secs();
    Ok(format_epoch_utc(secs))
}

/// Format unix seconds as `YYYY-MM-DDTHH:MM:SSZ` without external crates.
fn format_epoch_utc(secs: u64) -> String {
    // Days since epoch -> civil date (Howard Hinnant's algorithm).
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The append-only log. Entries are never mutated in place.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FindingLog {
    pub entries: Vec<LogEntry>,
}

impl FindingLog {
    pub fn new() -> Self {
        FindingLog { entries: vec![] }
    }

    /// Append a finding. Returns the new entry's sequence number.
    pub fn append(&mut self, actor: &str, text: &str) -> Result<u64> {
        let seq = self.entries.len() as u64;
        let prev_hash = self
            .entries
            .last()
            .map(|e| e.hash.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        let entry = LogEntry::new(seq, utc_now_iso()?, actor.to_string(), text.to_string(), prev_hash);
        self.entries.push(entry);
        Ok(seq)
    }

    /// Verify the whole chain. Returns the first broken sequence number, if any.
    pub fn verify(&self) -> Result<()> {
        let mut prev = "GENESIS".to_string();
        for e in &self.entries {
            if e.prev_hash != prev {
                anyhow::bail!("chain broken at seq {}: prev_hash mismatch", e.seq);
            }
            let recomputed =
                LogEntry::compute_hash(e.seq, &e.ts_utc, &e.actor, &e.text, &e.prev_hash);
            if recomputed != e.hash {
                anyhow::bail!("chain broken at seq {}: hash mismatch (tampered?)", e.seq);
            }
            prev = e.hash.clone();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_and_verify_roundtrip() {
        let mut log = FindingLog::new();
        log.append("tester", "first finding").unwrap();
        log.append("tester", "second finding").unwrap();
        assert!(log.verify().is_ok());
        assert_eq!(log.entries.len(), 2);
        assert_eq!(log.entries[0].seq, 0);
        assert_eq!(log.entries[1].prev_hash, log.entries[0].hash);
    }

    #[test]
    fn tampering_breaks_verification() {
        let mut log = FindingLog::new();
        log.append("tester", "first finding").unwrap();
        log.entries[0].text = "edited finding".to_string();
        assert!(log.verify().is_err());
    }

    #[test]
    fn epoch_formatting_spot_check() {
        // 2026-10-10T00:00:00Z
        assert_eq!(format_epoch_utc(1_791_590_400), "2026-10-10T00:00:00Z");
    }
}
