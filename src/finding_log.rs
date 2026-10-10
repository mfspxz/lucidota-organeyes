//! Append-only, hash-chained finding log.
//!
//! Every recorded finding links to the previous entry's hash, so the log is
//! tamper-evident: any edit or deletion breaks the chain. SHA-256 via the
//! `sha2` crate — no hand-rolled crypto, ever.

use crate::digest::{hex_encode, utc_now_iso};
use anyhow::Result;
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
    use crate::digest::format_epoch_utc;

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
