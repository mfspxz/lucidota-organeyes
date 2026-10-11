//! The 5%: AI judgment behind a trait boundary.
//!
//! Exactly two judgment points are permitted, and both are fenced here:
//!
//! 1. `score_hypothesis` — given a hypothesis and deterministic evidence,
//!    return a scored verdict.
//! 2. `write_brief` — given deterministic facts, render a natural-language
//!    brief.
//!
//! The deterministic core (`model`, `store`, `query`, `finding_log`) never
//! calls this trait. The core cannot be swayed by an LLM because it cannot
//! see one. `ProviderJudge` shells out to the provider skill CLIs — the only
//! network in the whole program, and it lives exclusively behind this trait.

use anyhow::{Context, Result};
use std::process::Command;

/// A scored verdict on a hypothesis. `basis` names the evidence the score
/// rests on — a score without a basis is a vibe, and vibes are rejected.
#[derive(Debug, Clone)]
pub struct HypothesisScore {
    /// 0.0 (refuted) .. 1.0 (established). -1.0 means "cannot score".
    pub score: f64,
    pub verdict: String,
    pub basis: String,
    pub judge: String,
}

/// The judgment boundary. Implementations: `NullJudge` (deterministic,
/// refuses to invent) and `ProviderJudge` (shells to a provider CLI).
pub trait Judge {
    fn name(&self) -> &str;

    /// Judgment point 1: score a hypothesis against supplied evidence.
    /// `evidence` is deterministic text assembled by the caller (facts,
    /// chains, gaps) — the judge never fetches its own context.
    fn score_hypothesis(&self, hypothesis: &str, evidence: &str) -> Result<HypothesisScore>;

    /// Judgment point 2: render a natural-language brief from deterministic
    /// facts. The facts are passed in; the judge adds prose, not claims.
    fn write_brief(&self, subject: &str, facts: &str) -> Result<String>;
}

/// Deterministic judge: no LLM, no invention. Scores by support ratio:
/// confirmed-supporting links vs questioning links found in the evidence
/// block the caller assembled. Anything it cannot count, it declines.
pub struct NullJudge;

impl Judge for NullJudge {
    fn name(&self) -> &str {
        "null (deterministic)"
    }

    fn score_hypothesis(&self, hypothesis: &str, evidence: &str) -> Result<HypothesisScore> {
        let supports = evidence.matches("supports").count()
            + evidence.matches("evidences").count()
            + evidence.matches("amplifies").count();
        let questions = evidence.matches("questions").count();
        let total = supports + questions;
        let prompt = format!("HYPOTHESIS: {hypothesis}\nEVIDENCE:\n{evidence}");
        if total == 0 {
            let s = HypothesisScore {
                score: -1.0,
                verdict: "cannot score: no supporting or questioning links in evidence"
                    .to_string(),
                basis: "evidence block contained no scored relations".to_string(),
                judge: self.name().to_string(),
            };
            crate::behavior::log_judge_call(
                self.name(),
                &prompt,
                &s.verdict,
                "null judge: no model invoked; deterministic support-ratio scoring",
            )?;
            return Ok(s);
        }
        let score = supports as f64 / total as f64;
        let verdict = if score >= 0.8 {
            "supported"
        } else if score >= 0.5 {
            "mixed"
        } else {
            "weak"
        }
        .to_string();
        let s = HypothesisScore {
            score,
            verdict,
            basis: format!(
                "hypothesis: {hypothesis} | deterministic support ratio {supports}/{total}"
            ),
            judge: self.name().to_string(),
        };
        crate::behavior::log_judge_call(
            self.name(),
            &prompt,
            &format!("SCORE: {}\nVERDICT: {}", s.score, s.verdict),
            "null judge: no model invoked; deterministic support-ratio scoring",
        )?;
        Ok(s)
    }

    fn write_brief(&self, subject: &str, facts: &str) -> Result<String> {
        let brief = format!(
            "BRIEF (deterministic, no AI prose): {subject}\n\n{facts}\n\n[NullJudge adds no narrative. Use --judge groq|deepseek for a generated brief.]"
        );
        crate::behavior::log_judge_call(
            self.name(),
            &format!("SUBJECT: {subject}\nFACTS:\n{facts}"),
            &brief,
            "null judge: no model invoked; deterministic brief assembly",
        )?;
        Ok(brief)
    }
}

/// Which provider CLI to shell out to.
#[derive(Debug, Clone, Copy)]
pub enum Provider {
    Groq,
    DeepSeek,
}

impl Provider {
    fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "groq" => Some(Provider::Groq),
            "deepseek" => Some(Provider::DeepSeek),
            _ => None,
        }
    }

    fn cli(&self) -> (&str, Vec<String>) {
        match self {
            Provider::Groq => (
                "python3",
                vec![
                    "/home/hatch/workspace/skills/groq/bin/groq.py".to_string(),
                    "chat".to_string(),
                ],
            ),
            Provider::DeepSeek => (
                "python3",
                vec![
                    "/home/hatch/workspace/skills/deepseek/bin/deepseek-chat".to_string(),
                    "--model".to_string(),
                    "deepseek-flash".to_string(),
                ],
            ),
        }
    }
}

/// Judge that shells out to a provider skill CLI. The prompt is built from
/// caller-supplied deterministic facts only; the provider never sees the
/// graph directly and its output is labeled as judgment, not fact.
pub struct ProviderJudge {
    provider: Provider,
}

impl ProviderJudge {
    pub fn new(name: &str) -> Result<Self> {
        Provider::from_str(name)
            .map(|provider| ProviderJudge { provider })
            .with_context(|| format!("unknown judge '{name}'; want groq|deepseek"))
    }

    fn call(&self, prompt: &str, max_tokens: &str) -> Result<String> {
        let (bin, mut args) = self.provider.cli();
        // NOTE: both skill CLIs take the prompt as the first positional arg,
        // flags after. Order matters — do not rearrange.
        args.push(prompt.to_string());
        args.push("--max-tokens".to_string());
        args.push(max_tokens.to_string());
        let out = Command::new(bin)
            .args(&args)
            .output()
            .context("spawning provider CLI")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            // The failed call is logged too: provider failures are behavior.
            let _ = crate::behavior::log_judge_call(
                self.name(),
                prompt,
                "",
                &format!("provider CLI failed: {}", err.trim()),
            );
            anyhow::bail!("provider CLI failed: {err}");
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        // Every model call lands in the behavior ledger: model, token
        // estimates, and behavior notes (clean? CoT leak? empty?).
        crate::behavior::log_judge_call(self.name(), prompt, &text, "provider judge call")?;
        Ok(text)
    }
}

impl Judge for ProviderJudge {
    fn name(&self) -> &str {
        match self.provider {
            Provider::Groq => "groq (qwen3.8-27b)",
            Provider::DeepSeek => "deepseek-flash",
        }
    }

    fn score_hypothesis(&self, hypothesis: &str, evidence: &str) -> Result<HypothesisScore> {
        let prompt = format!(
            "You are a skeptical analyst. Score this hypothesis 0.0 (refuted) to 1.0 (established) \
             using ONLY the evidence below. If the evidence is insufficient, say so explicitly and \
             give a score of -1.0. Reply in exactly three lines:\nSCORE: <number>\nVERDICT: <one sentence>\nBASIS: <which evidence items support or undermine it>\n\nHYPOTHESIS: {hypothesis}\n\nEVIDENCE:\n{evidence}"
        );
        let raw = self.call(&prompt, "512")?;
        let mut score = -1.0;
        let mut verdict = String::new();
        let mut basis = String::new();
        for line in raw.lines() {
            let l = line.trim();
            if let Some(v) = l.strip_prefix("SCORE:") {
                score = v.trim().parse().unwrap_or(-1.0);
            } else if let Some(v) = l.strip_prefix("VERDICT:") {
                verdict = v.trim().to_string();
            } else if let Some(v) = l.strip_prefix("BASIS:") {
                basis = v.trim().to_string();
            }
        }
        if !( -1.0..=1.0).contains(&score) {
            score = -1.0;
        }
        if verdict.is_empty() {
            verdict = "provider returned unstructured output".to_string();
        }
        Ok(HypothesisScore {
            score,
            verdict,
            basis,
            judge: self.name().to_string(),
        })
    }

    fn write_brief(&self, subject: &str, facts: &str) -> Result<String> {
        let prompt = format!(
            "Write a tight intelligence brief (max 300 words) about: {subject}\n\n\
             Use ONLY the facts below. Do not invent names, numbers, or events. Where a fact's \
             confidence is below confirmed, say so. End with the single most important open \
             question.\n\nFACTS:\n{facts}"
        );
        let body = self.call(&prompt, "1024")?;
        Ok(format!(
            "BRIEF (AI-generated prose — claims rest on the facts below, not on the model):\n\n{body}"
        ))
    }
}

/// Build the judge requested by CLI flag: `none` (default), `groq`, `deepseek`.
pub fn judge_from_flag(flag: &str) -> Result<Box<dyn Judge>> {
    match flag.to_ascii_lowercase().as_str() {
        "none" => Ok(Box::new(NullJudge)),
        "groq" | "deepseek" => Ok(Box::new(ProviderJudge::new(flag)?)),
        other => anyhow::bail!("unknown --judge '{other}'; want none|groq|deepseek"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_judge_scores_support_ratio() {
        let j = NullJudge;
        let s = j
            .score_hypothesis("h", "a supports b. b evidences c. d questions e.")
            .unwrap();
        assert!((s.score - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(s.verdict, "mixed");
    }

    #[test]
    fn null_judge_declines_without_evidence() {
        let j = NullJudge;
        let s = j.score_hypothesis("h", "nothing relevant here").unwrap();
        assert_eq!(s.score, -1.0);
    }

    #[test]
    fn null_judge_brief_is_deterministic() {
        let j = NullJudge;
        let b = j.write_brief("X", "fact1").unwrap();
        assert!(b.contains("fact1"));
        assert!(b.contains("deterministic"));
    }

    #[test]
    fn judge_flag_parsing() {
        assert!(judge_from_flag("none").is_ok());
        assert!(judge_from_flag("bogus").is_err());
        // groq/deepseek construct fine without calling the network
        assert!(judge_from_flag("groq").is_ok());
        assert!(judge_from_flag("deepseek").is_ok());
    }
}

// ============================================================================
// G-07 brief-generation trait (organeyes-w10, lane organeyes-g-07-brief-trait).
// Work-order-to-lane-brief compilation boundary. This module is additive:
// nothing above this line is touched. See work-orders/G/07-brief-trait.md.
// ============================================================================

/// Brief-generation trait: compiles a work order's subject node +
/// neighborhood into a markdown lane brief.
///
/// Provider-agnostic by construction: the signature names no inference
/// provider, no CLI, no API client, no model id. Implementations may call
/// a provider internally (behind their own boundary), but callers — and
/// the deterministic core — only ever see `BriefInput` in and markdown
/// out. The trait is object-safe: `&dyn BriefGeneration` requires naming
/// no provider type.
pub mod brief_gen {
    use anyhow::Result;

    /// Deterministic input to brief generation: the subject work-order
    /// node's id plus its assembled neighborhood as (node_id, depth)
    /// pairs, shallowest first. Plain data — the compiler (caller)
    /// assembles it from `query::neighborhood` output; the trait never
    /// fetches its own context.
    #[derive(Debug, Clone)]
    pub struct BriefInput {
        pub node_id: String,
        pub neighborhood: Vec<(String, usize)>,
    }

    impl BriefInput {
        pub fn new(node_id: impl Into<String>, neighborhood: Vec<(String, usize)>) -> Self {
            BriefInput {
                node_id: node_id.into(),
                neighborhood,
            }
        }
    }

    /// Compile a lane brief (markdown) for a work order.
    ///
    /// Deterministic implementations must label their output as
    /// deterministic; AI-backed implementations must label the prose as
    /// judgment (claims rest on the facts, not on the model), per the
    /// `Judge` contract above.
    pub trait BriefGeneration {
        fn generate_brief(&self, input: &BriefInput) -> Result<String>;
    }

    /// Guardrail: the trait is usable as a trait object without naming
    /// any provider type — the provider-agnosticism is structural, not
    /// by convention.
    pub fn as_dyn(b: &dyn BriefGeneration) -> &dyn BriefGeneration {
        b
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn brief_input_new_round_trips() {
            let i = BriefInput::new("company:acme", vec![("person:boss".to_string(), 1)]);
            assert_eq!(i.node_id, "company:acme");
            assert_eq!(i.neighborhood, vec![("person:boss".to_string(), 1)]);
        }
    }
}

/// G-07 done-state tests: `cargo test judge::brief_trait` — the
/// `BriefGeneration` trait is provider-agnostic: input is node id +
/// neighborhood, output is a markdown brief, and no inference-provider
/// type appears in the signature. Delimited module; the sibling
/// lane's tests are untouched.
#[cfg(test)]
mod brief_trait {
    use super::brief_gen::{as_dyn, BriefGeneration, BriefInput};
    use anyhow::Result;

    /// A compiler with zero provider involvement — proves the trait can be
    /// satisfied with no inference provider anywhere in the picture.
    struct DeterministicCompiler;

    impl BriefGeneration for DeterministicCompiler {
        fn generate_brief(&self, input: &BriefInput) -> Result<String> {
            let mut md = format!("# Lane brief: {}\n\n", input.node_id);
            md.push_str("## Neighborhood\n\n");
            for (id, depth) in &input.neighborhood {
                md.push_str(&format!("- depth {depth}: `{id}`\n"));
            }
            Ok(md)
        }
    }

    #[test]
    fn brief_trait() {
        // Usable as a trait object without naming any provider type.
        let compiler = DeterministicCompiler;
        let b: &dyn BriefGeneration = as_dyn(&compiler);
        let input = BriefInput::new(
            "company:acme",
            vec![
                ("person:boss".to_string(), 1),
                ("product:widget".to_string(), 2),
            ],
        );
        let md = b.generate_brief(&input).unwrap();
        assert!(md.starts_with("# Lane brief: company:acme"));
        assert!(md.contains("person:boss"));
        assert!(md.contains("product:widget"));
    }
}

