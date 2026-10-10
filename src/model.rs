//! Deterministic entity-graph model.
//!
//! Typed nodes, a controlled relationship vocabulary, and a six-level
//! confidence scale. Nothing here touches the network or an LLM: this is the
//! 95% — pure machinery. AI judgment lives behind the `Judge` trait in
//! `judge.rs` and is never consulted by this module.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

/// Node kinds. The `type:slug` id convention is enforced at ingest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeType {
    Person,
    Product,
    Company,
    Finding,
    Channel,
    ContactPoint,
}

impl NodeType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "person" => Some(NodeType::Person),
            "product" => Some(NodeType::Product),
            "company" => Some(NodeType::Company),
            "finding" => Some(NodeType::Finding),
            "channel" => Some(NodeType::Channel),
            "contact_point" => Some(NodeType::ContactPoint),
            _ => None,
        }
    }

    /// The id prefix every node of this type must carry (`type:slug`).
    pub fn id_prefix(self) -> &'static str {
        match self {
            NodeType::Person => "person:",
            NodeType::Product => "product:",
            NodeType::Company => "company:",
            NodeType::Finding => "finding:",
            NodeType::Channel => "channel:",
            NodeType::ContactPoint => "contact_point:",
        }
    }
}

/// Six-level confidence scale. Total order per docs/contracts/confidence.md:
/// `confirmed > likely > plausible > argued > speculative > unverified`
/// (rank 6..1 — higher rank = stronger epistemic warrant).
/// `confirmed` (measured / multi-source) · `likely` · `plausible` ·
/// `argued` (analyst inference) · `speculative` (diligence question) ·
/// `unverified` (raw intake; the default for every new edge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Confirmed,
    Likely,
    Plausible,
    Argued,
    Speculative,
    Unverified,
}

// Total order is implemented explicitly, NOT derived: derived Ord would rank
// by declaration order and invert the contract (confirmed would sort below
// likely). The contract is authoritative; the impl below makes `confirmed`
// the greatest element.
impl PartialOrd for Confidence {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Confidence {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

impl Default for Confidence {
    /// Contract rule: new edges enter at `unverified`. There is no
    /// higher default.
    fn default() -> Self {
        Confidence::Unverified
    }
}

impl Confidence {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "confirmed" => Some(Confidence::Confirmed),
            "likely" => Some(Confidence::Likely),
            "plausible" => Some(Confidence::Plausible),
            "argued" => Some(Confidence::Argued),
            "speculative" => Some(Confidence::Speculative),
            "unverified" => Some(Confidence::Unverified),
            _ => None,
        }
    }

    /// Rank 1..=6 per the contract's table (A-13). Higher rank = stronger
    /// epistemic warrant. The single source of truth for the total order.
    pub fn rank(self) -> u8 {
        match self {
            Confidence::Confirmed => 6,
            Confidence::Likely => 5,
            Confidence::Plausible => 4,
            Confidence::Argued => 3,
            Confidence::Speculative => 2,
            Confidence::Unverified => 1,
        }
    }

    /// The contract's BELOW_CONFIRMED threshold: every value the map cannot
    /// yet assert as fact (rank < 6). The `gaps` query returns exactly these.
    pub fn below_confirmed(self) -> bool {
        self.rank() < 6
    }

    pub fn is_confirmed(self) -> bool {
        self.rank() == 6
    }
}

impl fmt::Display for Confidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Confidence::Confirmed => "confirmed",
            Confidence::Likely => "likely",
            Confidence::Plausible => "plausible",
            Confidence::Argued => "argued",
            Confidence::Speculative => "speculative",
            Confidence::Unverified => "unverified",
        };
        write!(f, "{s}")
    }
}

/// Controlled relationship vocabulary. Unknown relations are rejected at
/// ingest — drift is contained at the boundary, not in the core.
pub const RELATIONS: &[&str] = &[
    "owns",
    "operates",
    "founded",
    "cofounded",
    "leads",
    "affiliated_with",
    "likely_alt_of",
    "invested_in",
    "prospecting",
    "competes_with",
    "threatens",
    "has_finding",
    "supports",
    "amplifies",
    "evidences",
    "includes",
    "questions",
    "acquires_via",
    "suggests",
    "offers",
    "reached_via",
    "listed_in",
    "missing_from",
    "appeared_on",
    "adjacent_to",
    "powers",
];

/// Relations that link findings to findings — the leverage-chain substrate.
pub const FINDING_LINK_RELS: &[&str] = &["supports", "amplifies", "evidences", "questions"];

/// Relations allowed as the final hop into a non-finding target when
/// tracing leverage chains.
pub const TERMINAL_RELS: &[&str] = &["has_finding", "owns", "operates", "leads", "founded"];

pub fn is_relation(rel: &str) -> bool {
    RELATIONS.contains(&rel)
}

/// The four first-class mapping layers. Every node lives on exactly one.
/// Assignment is deterministic (see `Layer::for_node`): explicit
/// `attrs.layer` wins, otherwise the node type maps, and `finding` nodes
/// inherit the layer of their (lexicographically first) `has_finding`
/// source, falling back to Market.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Human,
    Technical,
    Jurisdictional,
    Market,
}

impl Layer {
    /// Exact, case-sensitive parse of the four canonical layer strings.
    /// `"HUMAN"`, `"human "`, `""` and friends do NOT parse — per the A-12
    /// contract the parser never coerces; unknown stays unknown.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "human" => Some(Layer::Human),
            "technical" => Some(Layer::Technical),
            "jurisdictional" => Some(Layer::Jurisdictional),
            "market" => Some(Layer::Market),
            _ => None,
        }
    }

    /// Base layer for a node type, before finding-inheritance.
    pub fn base_for(node_type: NodeType) -> Self {
        match node_type {
            NodeType::Person => Layer::Human,
            NodeType::Product => Layer::Technical,
            NodeType::Company => Layer::Jurisdictional,
            NodeType::Channel | NodeType::ContactPoint => Layer::Market,
            NodeType::Finding => Layer::Market, // refined by inheritance at ingest
        }
    }

    pub fn color(self) -> &'static str {
        match self {
            Layer::Human => "#e8a0bf",
            Layer::Technical => "#7fb3e8",
            Layer::Jurisdictional => "#a0d8a0",
            Layer::Market => "#e8c860",
        }
    }

    pub fn all() -> [Layer; 4] {
        [
            Layer::Human,
            Layer::Technical,
            Layer::Jurisdictional,
            Layer::Market,
        ]
    }
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Layer::Human => "human",
            Layer::Technical => "technical",
            Layer::Jurisdictional => "jurisdictional",
            Layer::Market => "market",
        };
        write!(f, "{s}")
    }
}

// ---------------------------------------------------------------------------
// Node identifiers — work order A-10 (`docs/contracts/ids.md`).
//
// Canonical form: `<kind>:<slug>`, ASCII-only, max 96 bytes total.
// kind: `[a-z][a-z0-9-]{0,31}` (max 32 bytes).
// slug: `[a-z0-9][a-z0-9-]{0,62}` (max 63 bytes).
// Exactly one `:`. No leading/trailing `-`, no `--` in either segment.
// The layer is a separate field on `Node` — never embedded in the ID.
//
// IDs are immutable once assigned: obtain them through
// `canonicalize_node_id` / `Node::new`, which store exactly the canonical
// form. Validation is a pure function over bytes.
// ---------------------------------------------------------------------------

/// Why a node-ID string (or raw input) was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeIdError {
    Empty,
    NonAscii,
    TooLong { len: usize },
    MissingSeparator,
    ExtraSeparator,
    EmptyKind,
    EmptySlug,
    KindTooLong { len: usize },
    SlugTooLong { len: usize },
    BadKindStart,
    BadSlugStart,
    BadKindChar(u8),
    BadSlugChar(u8),
    TrailingHyphen,
    ConsecutiveHyphens,
}

impl fmt::Display for NodeIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeIdError::Empty => write!(f, "node id is empty"),
            NodeIdError::NonAscii => write!(f, "node id must be ASCII"),
            NodeIdError::TooLong { len } => write!(f, "node id is {len} bytes, max 96"),
            NodeIdError::MissingSeparator => {
                write!(f, "node id needs exactly one ':', none found")
            }
            NodeIdError::ExtraSeparator => {
                write!(f, "node id needs exactly one ':', more than one found")
            }
            NodeIdError::EmptyKind => write!(f, "node id kind is empty"),
            NodeIdError::EmptySlug => write!(f, "node id slug is empty"),
            NodeIdError::KindTooLong { len } => write!(f, "kind is {len} bytes, max 32"),
            NodeIdError::SlugTooLong { len } => write!(f, "slug is {len} bytes, max 63"),
            NodeIdError::BadKindStart => {
                write!(f, "kind must start with a lowercase ASCII letter")
            }
            NodeIdError::BadSlugStart => {
                write!(f, "slug must start with a lowercase ASCII letter or digit")
            }
            NodeIdError::BadKindChar(c) => write!(f, "kind has invalid byte 0x{c:02x}"),
            NodeIdError::BadSlugChar(c) => write!(f, "slug has invalid byte 0x{c:02x}"),
            NodeIdError::TrailingHyphen => write!(f, "kind/slug must not end with '-'"),
            NodeIdError::ConsecutiveHyphens => write!(f, "kind/slug must not contain '--'"),
        }
    }
}

impl std::error::Error for NodeIdError {}

fn check_segment(seg: &[u8], is_kind: bool) -> Result<(), NodeIdError> {
    for &c in seg {
        let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
        if !ok {
            return Err(if is_kind {
                NodeIdError::BadKindChar(c)
            } else {
                NodeIdError::BadSlugChar(c)
            });
        }
    }
    if seg.last() == Some(&b'-') {
        return Err(NodeIdError::TrailingHyphen);
    }
    if seg.windows(2).any(|w| w == b"--") {
        return Err(NodeIdError::ConsecutiveHyphens);
    }
    Ok(())
}

/// Validate a canonical-form node ID: exactly `<kind>:<slug>` per the A-10
/// grammar. Pure function over bytes; no allocation.
pub fn validate_node_id(id: &str) -> Result<(), NodeIdError> {
    let b = id.as_bytes();
    if b.is_empty() {
        return Err(NodeIdError::Empty);
    }
    if !b.is_ascii() {
        return Err(NodeIdError::NonAscii);
    }
    if b.len() > 96 {
        return Err(NodeIdError::TooLong { len: b.len() });
    }
    let i = match b.iter().position(|&c| c == b':') {
        Some(i) => i,
        None => return Err(NodeIdError::MissingSeparator),
    };
    if b[i + 1..].contains(&b':') {
        return Err(NodeIdError::ExtraSeparator);
    }
    let (kind, slug) = (&b[..i], &b[i + 1..]);
    if kind.is_empty() {
        return Err(NodeIdError::EmptyKind);
    }
    if slug.is_empty() {
        return Err(NodeIdError::EmptySlug);
    }
    if kind.len() > 32 {
        return Err(NodeIdError::KindTooLong { len: kind.len() });
    }
    if slug.len() > 63 {
        return Err(NodeIdError::SlugTooLong { len: slug.len() });
    }
    if !kind[0].is_ascii_lowercase() {
        return Err(NodeIdError::BadKindStart);
    }
    if !(slug[0].is_ascii_lowercase() || slug[0].is_ascii_digit()) {
        return Err(NodeIdError::BadSlugStart);
    }
    check_segment(kind, true)?;
    check_segment(slug, false)?;
    Ok(())
}

/// True iff `id` is already in canonical form.
pub fn is_valid_node_id(id: &str) -> bool {
    validate_node_id(id).is_ok()
}

/// Canonicalize raw input into a node ID, per A-10 §"Canonicalization":
/// strip surrounding whitespace, ASCII-lowercase, collapse each maximal run
/// of whitespace/underscores to one `-`, then validate. Deterministic and
/// idempotent — a canonical ID maps to itself.
pub fn canonicalize_node_id(input: &str) -> Result<String, NodeIdError> {
    let trimmed = input.trim_matches(|c: char| c.is_whitespace());
    let lowered = trimmed.to_ascii_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut in_run = false;
    for c in lowered.chars() {
        if c == '_' || c.is_whitespace() {
            if !in_run {
                out.push('-');
                in_run = true;
            }
        } else {
            out.push(c);
            in_run = false;
        }
    }
    validate_node_id(&out)?;
    Ok(out)
}

/// Serialize an attrs map with keys in sorted order.
///
/// `Node.attrs` is a `HashMap` (frozen field type), whose iteration order is
/// nondeterministic — serializing it directly would make JSONL output vary
/// run to run and break byte-identical round-trips. Sorting at the boundary
/// keeps the field type frozen while making every emitted line deterministic.
fn sorted_attrs<S>(
    attrs: &HashMap<String, serde_json::Value>,
    ser: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let ordered: std::collections::BTreeMap<_, _> = attrs.iter().collect();
    ordered.serialize(ser)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: NodeType,
    pub label: String,
    pub layer: Layer,
    #[serde(default, serialize_with = "sorted_attrs")]
    pub attrs: HashMap<String, serde_json::Value>,
}

impl Node {
    /// Build a node from raw input, canonicalizing the ID per A-10.
    /// The stored `id` is exactly the canonical form — treat it as immutable
    /// afterwards. Rejects anything that does not canonicalize to a valid
    /// `<kind>:<slug>` ID.
    pub fn new(
        id: &str,
        node_type: NodeType,
        label: &str,
        layer: Layer,
    ) -> Result<Self, NodeIdError> {
        Ok(Node {
            id: canonicalize_node_id(id)?,
            node_type,
            label: label.to_string(),
            layer,
            attrs: HashMap::new(),
        })
    }

    /// Explicit node-level confidence, if the ingested data declares one
    /// (e.g. the agency graph carries `attrs.confidence`). `None` means
    /// "not declared" — never inferred, never defaulted.
    pub fn declared_confidence(&self) -> Option<Confidence> {
        self.attrs
            .get("confidence")
            .and_then(|v| v.as_str())
            .and_then(Confidence::from_str)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub rel: String,
    #[serde(default)]
    pub attrs: HashMap<String, serde_json::Value>,
}

impl Edge {
    /// Confidence of this edge; missing or unparseable degrades to
    /// `Unverified` — never to a stronger claim.
    pub fn confidence(&self) -> Confidence {
        self.attrs
            .get("confidence")
            .and_then(|v| v.as_str())
            .and_then(Confidence::from_str)
            .unwrap_or(Confidence::Unverified)
    }

    pub fn source(&self) -> &str {
        self.attrs
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confidence_ordering_matches_contract() {
        // docs/contracts/confidence.md: confirmed > likely > plausible >
        // argued > speculative > unverified. The previous derived ordering
        // inverted this; the explicit Ord impl above makes the contract
        // authoritative.
        assert!(Confidence::Confirmed > Confidence::Likely);
        assert!(Confidence::Likely > Confidence::Plausible);
        assert!(Confidence::Plausible > Confidence::Argued);
        assert!(Confidence::Argued > Confidence::Speculative);
        assert!(Confidence::Speculative > Confidence::Unverified);
    }

    #[test]
    fn confidence_ranks_match_contract_table() {
        assert_eq!(Confidence::Confirmed.rank(), 6);
        assert_eq!(Confidence::Likely.rank(), 5);
        assert_eq!(Confidence::Plausible.rank(), 4);
        assert_eq!(Confidence::Argued.rank(), 3);
        assert_eq!(Confidence::Speculative.rank(), 2);
        assert_eq!(Confidence::Unverified.rank(), 1);
    }

    #[test]
    fn confidence_total_order_is_consistent() {
        let weakest_first = [
            Confidence::Unverified,
            Confidence::Speculative,
            Confidence::Argued,
            Confidence::Plausible,
            Confidence::Likely,
            Confidence::Confirmed,
        ];
        let mut sorted = weakest_first;
        sorted.sort();
        assert_eq!(sorted, weakest_first);
        // max = strongest epistemic warrant, min = weakest
        assert_eq!(weakest_first.iter().max(), Some(&Confidence::Confirmed));
        assert_eq!(weakest_first.iter().min(), Some(&Confidence::Unverified));
        // totality: every pair comparable
        for a in weakest_first {
            for b in weakest_first {
                assert!(a.partial_cmp(&b).is_some());
            }
        }
    }

    #[test]
    fn confidence_below_confirmed_threshold() {
        assert!(!Confidence::Confirmed.below_confirmed());
        assert!(Confidence::Confirmed.is_confirmed());
        for c in [
            Confidence::Likely,
            Confidence::Plausible,
            Confidence::Argued,
            Confidence::Speculative,
            Confidence::Unverified,
        ] {
            assert!(c.below_confirmed());
            assert!(!c.is_confirmed());
        }
    }

    #[test]
    fn confidence_default_is_unverified() {
        // Contract: new edges enter at unverified; no higher default.
        assert_eq!(Confidence::default(), Confidence::Unverified);
    }

    #[test]
    fn confidence_from_str_round_trips() {
        for c in [
            Confidence::Confirmed,
            Confidence::Likely,
            Confidence::Plausible,
            Confidence::Argued,
            Confidence::Speculative,
            Confidence::Unverified,
        ] {
            assert_eq!(Confidence::from_str(&c.to_string()), Some(c));
        }
        assert_eq!(Confidence::from_str("bogus"), None);
        assert_eq!(Confidence::from_str(""), None);
    }

    #[test]
    fn missing_confidence_degrades_to_unverified() {
        let e = Edge {
            from: "a".into(),
            to: "b".into(),
            rel: "owns".into(),
            attrs: HashMap::new(),
        };
        assert_eq!(e.confidence(), Confidence::Unverified);
    }

    #[test]
    fn node_type_prefixes_match_ids() {
        assert_eq!(NodeType::Person.id_prefix(), "person:");
        assert_eq!(NodeType::ContactPoint.id_prefix(), "contact_point:");
    }
}

/// B-01 acceptance tests: A-10 node-ID grammar + canonicalization, A-12
/// layer strictness, and byte-identical JSONL round-trips.
#[cfg(test)]
mod node_tests {
    use super::*;

    #[test]
    fn contract_valid_examples_canonicalize_to_themselves() {
        for id in [
            "person:sean-jordan",
            "org:embed-ai-solutions-ltd",
            "domain:managestrata-ca",
        ] {
            assert_eq!(canonicalize_node_id(id).unwrap(), id);
            assert!(is_valid_node_id(id));
        }
    }

    #[test]
    fn contract_invalid_examples_are_rejected() {
        // Uppercase is not canonical; the raw string is not a valid ID.
        assert!(!is_valid_node_id("Person:Sean-Jordan"));
        // Empty slug.
        assert_eq!(validate_node_id("person:"), Err(NodeIdError::EmptySlug));
        // Raw space violates the charset.
        assert!(!is_valid_node_id("person:sean jordan"));
    }

    #[test]
    fn canonicalization_folds_whitespace_and_underscores() {
        assert_eq!(
            canonicalize_node_id("  Person:Sean__Jordan  ").unwrap(),
            "person:sean-jordan"
        );
        assert_eq!(
            canonicalize_node_id("org:embed\tai\nsolutions").unwrap(),
            "org:embed-ai-solutions"
        );
        // Idempotent: canonical input maps to itself.
        let once = canonicalize_node_id("Person:Sean_Jordan").unwrap();
        assert_eq!(canonicalize_node_id(&once).unwrap(), once);
    }

    #[test]
    fn length_limits_enforced() {
        let id96 = format!("{}:{}", "k".repeat(32), "s".repeat(63));
        assert_eq!(id96.len(), 96);
        assert!(is_valid_node_id(&id96));
        assert!(!is_valid_node_id(&format!("{id96}x"))); // 97 bytes
        assert_eq!(
            validate_node_id(&format!("{}:s", "k".repeat(33))),
            Err(NodeIdError::KindTooLong { len: 33 })
        );
        assert_eq!(
            validate_node_id(&format!("k:{}", "s".repeat(64))),
            Err(NodeIdError::SlugTooLong { len: 64 })
        );
    }

    #[test]
    fn grammar_details() {
        assert_eq!(validate_node_id("1person:a"), Err(NodeIdError::BadKindStart));
        // Leading '-' fails the first-char rule before the hyphen rule.
        assert_eq!(validate_node_id("person:-a"), Err(NodeIdError::BadSlugStart));
        assert_eq!(validate_node_id("person:a-"), Err(NodeIdError::TrailingHyphen));
        assert_eq!(
            validate_node_id("person:a--b"),
            Err(NodeIdError::ConsecutiveHyphens)
        );
        assert_eq!(validate_node_id("person:a:b"), Err(NodeIdError::ExtraSeparator));
        assert_eq!(
            validate_node_id("person"),
            Err(NodeIdError::MissingSeparator)
        );
        assert_eq!(validate_node_id(":a"), Err(NodeIdError::EmptyKind));
        assert_eq!(validate_node_id(""), Err(NodeIdError::Empty));
        assert_eq!(
            validate_node_id("per_son:a"),
            Err(NodeIdError::BadKindChar(b'_'))
        );
        // Slug may start with a digit.
        assert_eq!(validate_node_id("person:9lives"), Ok(()));
        // Non-ASCII rejected.
        assert_eq!(validate_node_id("person:caf\u{e9}"), Err(NodeIdError::NonAscii));
    }

    #[test]
    fn node_new_stores_canonical_id_and_rejects_garbage() {
        let n = Node::new(
            " Person:Sean_Jordan ",
            NodeType::Person,
            "Sean Jordan",
            Layer::Human,
        )
        .unwrap();
        assert_eq!(n.id, "person:sean-jordan");
        assert!(Node::new("person:", NodeType::Person, "x", Layer::Human).is_err());
        assert!(Node::new("nope", NodeType::Person, "x", Layer::Human).is_err());
    }

    #[test]
    fn layer_from_str_is_exact_and_case_sensitive() {
        assert_eq!(Layer::from_str("human"), Some(Layer::Human));
        assert_eq!(Layer::from_str("technical"), Some(Layer::Technical));
        assert_eq!(Layer::from_str("jurisdictional"), Some(Layer::Jurisdictional));
        assert_eq!(Layer::from_str("market"), Some(Layer::Market));
        for bad in ["HUMAN", "Human", "human ", " human", "", "social", "null"] {
            assert_eq!(Layer::from_str(bad), None, "must reject {bad:?}");
        }
    }

    #[test]
    fn node_jsonl_round_trip_is_byte_identical() {
        let mut n = Node::new(
            "org:embed-ai-solutions-ltd",
            NodeType::Company,
            "Embed AI Solutions Ltd",
            Layer::Jurisdictional,
        )
        .unwrap();
        n.attrs.insert("zebra".into(), serde_json::json!("last"));
        n.attrs.insert("apple".into(), serde_json::json!(1));
        n.attrs
            .insert("middle".into(), serde_json::json!({"nested": true}));
        let line = serde_json::to_string(&n).unwrap();
        assert!(
            line.contains("\"type\":\"company\""),
            "node_type serializes as \"type\": {line}"
        );
        assert!(
            line.contains("\"layer\":\"jurisdictional\""),
            "layer serializes lowercase: {line}"
        );
        let n2: Node = serde_json::from_str(&line).unwrap();
        let line2 = serde_json::to_string(&n2).unwrap();
        assert_eq!(line, line2, "JSONL round-trip must be byte-identical");
        // Deterministic across instances: insertion order must not leak.
        let mut m = Node::new(
            "org:embed-ai-solutions-ltd",
            NodeType::Company,
            "Embed AI Solutions Ltd",
            Layer::Jurisdictional,
        )
        .unwrap();
        m.attrs.insert("apple".into(), serde_json::json!(1));
        m.attrs.insert("zebra".into(), serde_json::json!("last"));
        m.attrs
            .insert("middle".into(), serde_json::json!({"nested": true}));
        assert_eq!(
            serde_json::to_string(&m).unwrap(),
            line,
            "attrs key order must be canonical regardless of insertion order"
        );
    }

    #[test]
    fn node_layer_deserialization_is_strict() {
        // "HUMAN" must not parse (A-12: exact, case-sensitive).
        let bad = r#"{"id":"person:a","type":"person","label":"A","layer":"HUMAN"}"#;
        assert!(serde_json::from_str::<Node>(bad).is_err());
        // Missing layer is a parse error.
        let missing = r#"{"id":"person:a","type":"person","label":"A"}"#;
        assert!(serde_json::from_str::<Node>(missing).is_err());
        // Canonical parses.
        let good = r#"{"id":"person:a","type":"person","label":"A","layer":"human"}"#;
        let n: Node = serde_json::from_str(good).unwrap();
        assert_eq!(n.layer, Layer::Human);
    }
}
