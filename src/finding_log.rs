//! Append-only, hash-chained finding log.
//!
//! Every recorded finding links to the previous entry's hash, so the log is
//! tamper-evident: any edit or deletion breaks the chain. SHA-256 via the
//! `sha2` crate — no hand-rolled crypto, ever.

use crate::digest::{hex_encode, utc_now_iso};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Entry kind. The audit (R-1, R-9) found fix-verification entries that
/// claimed PROVEN while the defect register filed the bypass, and a ledger
/// whose schema could not express "we were wrong". Reversals are
/// first-class here, not defects: a wrong claim gets a reversal entry
/// naming what changed and why, linked to the original sequence number.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LogKind {
    /// An ordinary recorded finding.
    Finding,
    /// A fix claim. `class_scope` is `instance-only` until a dedicated
    /// re-attack signs off on the class; no entry may claim PROVEN before
    /// that. (R-1: proofs verify the instance, never the class.)
    FixVerification {
        claim: String,
        proof: String,
        #[serde(default = "default_class_scope")]
        class_scope: String,
    },
    /// Reversal of a wrong claim. `supersedes_seq` points at the original
    /// entry; the old claim, the evidence against it, and the new claim are
    /// all recorded. One book for claims and defeats.
    Reversal {
        supersedes_seq: u64,
        old_claim: String,
        evidence: String,
        new_claim: String,
    },
}

fn default_class_scope() -> String {
    "instance-only".to_string()
}

impl Default for LogKind {
    fn default() -> Self {
        LogKind::Finding
    }
}

/// One entry in the finding log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    /// UTC ISO-8601 timestamp, set at append time.
    pub ts_utc: String,
    pub actor: String,
    pub text: String,
    #[serde(default)]
    pub kind: LogKind,
    pub prev_hash: String,
    pub hash: String,
}

impl LogEntry {
    fn compute_hash(
        seq: u64,
        ts_utc: &str,
        actor: &str,
        text: &str,
        kind: &LogKind,
        prev_hash: &str,
    ) -> String {
        let mut h = Sha256::new();
        h.update(prev_hash.as_bytes());
        h.update(seq.to_be_bytes());
        h.update(ts_utc.as_bytes());
        h.update(actor.as_bytes());
        h.update(text.as_bytes());
        // The kind is part of the hashed material: a finding silently
        // re-labeled as a fix-verification breaks the chain.
        let kind_json = serde_json::to_string(kind).unwrap_or_default();
        h.update(kind_json.as_bytes());
        hex_encode(&h.finalize())
    }

    fn new(
        seq: u64,
        ts_utc: String,
        actor: String,
        text: String,
        kind: LogKind,
        prev_hash: String,
    ) -> Self {
        let hash = Self::compute_hash(seq, &ts_utc, &actor, &text, &kind, &prev_hash);
        LogEntry {
            seq,
            ts_utc,
            actor,
            text,
            kind,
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
        self.append_kind(actor, text, LogKind::Finding)
    }

    /// Append an entry of any kind. A reversal must name an existing
    /// sequence number; a fix-verification carries instance-only scope
    /// unless the caller explicitly widens it after a re-attack sign-off.
    pub fn append_kind(&mut self, actor: &str, text: &str, kind: LogKind) -> Result<u64> {
        if let LogKind::Reversal { supersedes_seq, .. } = &kind {
            if *supersedes_seq as usize >= self.entries.len() {
                anyhow::bail!(
                    "reversal names nonexistent seq {supersedes_seq} (log has {} entries)",
                    self.entries.len()
                );
            }
        }
        let seq = self.entries.len() as u64;
        let prev_hash = self
            .entries
            .last()
            .map(|e| e.hash.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        let entry = LogEntry::new(
            seq,
            utc_now_iso()?,
            actor.to_string(),
            text.to_string(),
            kind,
            prev_hash,
        );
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
            let recomputed = LogEntry::compute_hash(
                e.seq,
                &e.ts_utc,
                &e.actor,
                &e.text,
                &e.kind,
                &e.prev_hash,
            );
            if recomputed != e.hash {
                anyhow::bail!("chain broken at seq {}: hash mismatch (tampered?)", e.seq);
            }
            prev = e.hash.clone();
        }
        Ok(())
    }

    /// in-toto Statement v1 export of the log (audit R-3).
    ///
    /// Dual sha256 subjects: the canonical entry list and the chain head.
    /// UNSIGNED — `signature_scheme: "ed25519"` is declared honestly as
    /// DECLARED-UNSIGNED via `signed: false` and the honesty note. This
    /// export adds zero verification power beyond the hash chain it
    /// re-states; claiming otherwise would be the adoption-sprint cosign
    /// lie (audit R-8), and we do not do that here.
    pub fn intoto_export(&self) -> Result<String> {
        use crate::digest::{sha256_hex, utc_now_iso};
        let entries_json = serde_json::to_string(&self.entries)?;
        let head = self
            .entries
            .last()
            .map(|e| e.hash.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        let stmt = serde_json::json!({
            "_type": "https://in-toto.io/Statement/v1",
            "signature_scheme": "ed25519",
            "signed": false,
            "honesty_note": "DECLARED-UNSIGNED: no signature is attached and none is claimed. This export carries zero verification power beyond the hash chain it re-states.",
            "subject": [
                {"name": "finding-log-entries", "digest": {"sha256": sha256_hex(&entries_json)}},
                {"name": "chain-head", "digest": {"sha256": sha256_hex(&head)}},
            ],
            "predicateType": "https://organeyes.dev/finding-log/v1",
            "predicate": {
                "entries": self.entries.len(),
                "head_hash": head,
                "exported_at": utc_now_iso()?,
            }
        });
        Ok(serde_json::to_string_pretty(&stmt)?)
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

    #[test]
    fn reversal_links_to_original_claim() {
        let mut log = FindingLog::new();
        log.append("tester", "betweenness fix verified GREEN").unwrap();
        let seq = log
            .append_kind(
                "tester",
                "reversal: fix bypassed by duplicate-edge variant",
                LogKind::Reversal {
                    supersedes_seq: 0,
                    old_claim: "betweenness fix verified GREEN".to_string(),
                    evidence: "red-team variant with duplicate edges re-inflated the score"
                        .to_string(),
                    new_claim: "fix holds the instance only; class still open".to_string(),
                },
            )
            .unwrap();
        assert_eq!(seq, 1);
        assert!(log.verify().is_ok());
        match &log.entries[1].kind {
            LogKind::Reversal { supersedes_seq, .. } => assert_eq!(*supersedes_seq, 0),
            k => panic!("expected reversal, got {k:?}"),
        }
    }

    #[test]
    fn reversal_of_nonexistent_seq_rejected() {
        let mut log = FindingLog::new();
        let err = log
            .append_kind(
                "tester",
                "bogus reversal",
                LogKind::Reversal {
                    supersedes_seq: 7,
                    old_claim: "x".into(),
                    evidence: "y".into(),
                    new_claim: "z".into(),
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("nonexistent seq"));
    }

    #[test]
    fn fix_verification_defaults_to_instance_scope() {
        let mut log = FindingLog::new();
        log.append_kind(
            "tester",
            "cut-vertex guard landed",
            LogKind::FixVerification {
                claim: "cut-vertex guard landed".to_string(),
                proof: "adversarial suite 12/12".to_string(),
                class_scope: default_class_scope(),
            },
        )
        .unwrap();
        assert!(log.verify().is_ok());
        match &log.entries[0].kind {
            LogKind::FixVerification { class_scope, .. } => {
                assert_eq!(class_scope, "instance-only")
            }
            k => panic!("expected fix-verification, got {k:?}"),
        }
    }

    #[test]
    fn kind_change_breaks_chain() {
        // Re-labeling a finding as a verified fix must not verify clean.
        let mut log = FindingLog::new();
        log.append("tester", "first finding").unwrap();
        log.entries[0].kind = LogKind::FixVerification {
            claim: "sneaky".into(),
            proof: "none".into(),
            class_scope: "class".into(),
        };
        assert!(log.verify().is_err());
    }

    #[test]
    fn legacy_entries_without_kind_still_load() {
        // Entries written before kinds existed deserialize as findings.
        let json = r#"{"seq":0,"ts_utc":"2026-10-10T00:00:00Z","actor":"op","text":"old","prev_hash":"GENESIS","hash":"abc"}"#;
        let e: LogEntry = serde_json::from_str(json).unwrap();
        assert!(matches!(e.kind, LogKind::Finding));
    }

    #[test]
    fn intoto_export_is_honestly_unsigned() {
        let mut log = FindingLog::new();
        log.append("tester", "first finding").unwrap();
        let text = log.intoto_export().unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["_type"], "https://in-toto.io/Statement/v1");
        assert_eq!(v["signature_scheme"], "ed25519");
        // the honesty that matters: no signature claimed, none implied
        assert_eq!(v["signed"], false);
        assert!(v["honesty_note"]
            .as_str()
            .unwrap()
            .contains("DECLARED-UNSIGNED"));
        assert!(v["honesty_note"]
            .as_str()
            .unwrap()
            .contains("zero verification power"));
        let subjects = v["subject"].as_array().unwrap();
        assert_eq!(subjects.len(), 2);
        for s in subjects {
            let d = s["digest"]["sha256"].as_str().unwrap();
            assert_eq!(d.len(), 64); // dual sha256 subjects
        }
        assert_eq!(v["predicate"]["entries"], 1);
    }
}
