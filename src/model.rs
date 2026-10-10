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

/// Six-level confidence scale, ordered strongest-first.
/// `confirmed` (measured / multi-source) · `likely` · `plausible` ·
/// `argued` (analyst inference) · `speculative` (diligence question) ·
/// `unverified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Confirmed,
    Likely,
    Plausible,
    Argued,
    Speculative,
    Unverified,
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
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: NodeType,
    pub label: String,
    pub layer: Layer,
    #[serde(default)]
    pub attrs: HashMap<String, serde_json::Value>,
}

impl Node {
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
    fn confidence_ordering_holds() {
        assert!(Confidence::Confirmed < Confidence::Likely);
        assert!(Confidence::Likely < Confidence::Plausible);
        assert!(Confidence::Plausible < Confidence::Argued);
        assert!(Confidence::Argued < Confidence::Speculative);
        assert!(Confidence::Speculative < Confidence::Unverified);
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
