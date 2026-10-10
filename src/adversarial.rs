//! Red-team fixtures for the deterministic analytics (audit R-1a).
//!
//! Property-style adversarial orgs that attempt to produce *misleading*
//! analytics: hidden cut vertices masked by duplicate edges, betweenness
//! inflated by topology, layer gaps hiding pressure paths, confidence
//! conflicts, empty and degenerate graphs. Each fixture states the analytic
//! result, why it is misleading, and the verdict badge / warning it must
//! carry. These tests PASS by demonstrating the guard (badge, warn label),
//! never by fixing the analytic away — the analytic is correct; the guard
//! is what keeps it honest.

#[cfg(test)]
mod tests {
    use crate::analytics::{betweenness, cut_vertices, layer_cut_vertices, shortest_path};
    use crate::model::{Edge, Layer, Node, NodeType};
    use crate::store::GraphStore;
    use crate::verdict::{
        analytic_warnings, friction_verdicts, leverage_verdicts, path_verdict,
        verdict_for_edges, ClaimVerdict,
    };
    use std::collections::HashMap;

    fn node(id: &str, t: NodeType, label: &str) -> Node {
        Node {
            id: id.to_string(),
            node_type: t,
            label: label.to_string(),
            layer: Layer::base_for(t),
            attrs: HashMap::new(),
        }
    }

    fn node_conf(id: &str, t: NodeType, label: &str, conf: &str) -> Node {
        let mut n = node(id, t, label);
        n.attrs.insert(
            "confidence".to_string(),
            serde_json::Value::String(conf.to_string()),
        );
        n
    }

    fn edge(from: &str, to: &str, rel: &str, conf: &str, source: &str) -> Edge {
        let mut attrs = HashMap::new();
        attrs.insert(
            "confidence".to_string(),
            serde_json::Value::String(conf.to_string()),
        );
        attrs.insert(
            "source".to_string(),
            serde_json::Value::String(source.to_string()),
        );
        Edge {
            from: from.to_string(),
            to: to.to_string(),
            rel: rel.to_string(),
            attrs,
        }
    }

    // 1. Empty org. Misleading reading: "no frictions found" as a claim of
    // robustness. Guard: there is no verdict at all — UNKNOWN by absence.
    #[test]
    fn empty_org_yields_no_verdicts() {
        let s = GraphStore::from_parts(vec![], vec![]);
        assert!(betweenness(&s).is_empty());
        assert!(cut_vertices(&s).is_empty());
        assert!(leverage_verdicts(&s, 5).is_empty());
        assert!(friction_verdicts(&s, &[]).is_empty());
        let (v, r) = verdict_for_edges("betweenness", &[]);
        assert_eq!(v, ClaimVerdict::Unknown);
        assert!(r.contains("insufficient graph"));
    }

    // 2. Single node. Misleading reading: betweenness score 0.0 presented
    // as "not a leverage point" — true but vacuous. Guard: UNKNOWN badge
    // (no incident structure), not a SOURCED zero.
    #[test]
    fn single_node_leverage_is_unknown_not_sourced() {
        let s = GraphStore::from_parts(vec![node("person:a", NodeType::Person, "A")], vec![]);
        let b = betweenness(&s);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].1, 0.0);
        let vs = leverage_verdicts(&s, 5);
        assert_eq!(vs.len(), 1);
        assert_eq!(vs[0].verdict, ClaimVerdict::Unknown);
    }

    // 3. Self-loop. Misleading reading: the loop counts as "activity" and
    // inflates importance. Guard: betweenness stays 0, no cut vertex, and
    // a WARN names the self-loop.
    #[test]
    fn self_loop_does_not_create_leverage() {
        let s = GraphStore::from_parts(
            vec![node("company:a", NodeType::Company, "A")],
            vec![edge("company:a", "company:a", "owns", "confirmed", "filing")],
        );
        let b = betweenness(&s);
        assert_eq!(b[0].1, 0.0);
        assert!(cut_vertices(&s).is_empty());
        let warns = s.soft_warnings();
        assert!(warns.iter().any(|w| w.contains("self-loop")));
    }

    // 4. Hidden cut vertex masked by duplicate edges. a-b has THREE
    // duplicate "owns" edges, b-c one. Misleading reading: "b is
    // triply-connected to a, so no single point of failure." Guard: the
    // undirected skeleton collapses multiplicity — b is still the cut
    // vertex — AND a WARN names the duplication.
    #[test]
    fn duplicate_edges_do_not_mask_cut_vertex() {
        let s = GraphStore::from_parts(
            vec![
                node("company:a", NodeType::Company, "A"),
                node("company:b", NodeType::Company, "B"),
                node("company:c", NodeType::Company, "C"),
            ],
            vec![
                edge("company:a", "company:b", "owns", "confirmed", "filing"),
                edge("company:a", "company:b", "owns", "confirmed", "filing"),
                edge("company:a", "company:b", "owns", "confirmed", "filing"),
                edge("company:b", "company:c", "owns", "confirmed", "filing"),
            ],
        );
        assert_eq!(cut_vertices(&s), vec!["company:b".to_string()]);
        let warns = s.soft_warnings();
        assert!(warns
            .iter()
            .any(|w| w.contains("duplicate edge") && w.contains("company:a")));
    }

    // 5. Star-vs-chain betweenness inflation. A star center sits on every
    // leaf-to-leaf shortest path — top leverage by construction — but all
    // edges are unverified gossip. Misleading reading: "center is the key
    // player (SOURCED)". Guard: UNKNOWN badge — no confirmed/likely
    // structure, so the ranking carries no claim.
    #[test]
    fn star_center_on_unverified_edges_is_unknown() {
        let mut nodes = vec![node("person:hub", NodeType::Person, "Hub")];
        let mut edges = vec![];
        for i in 0..5 {
            let id = format!("person:leaf{i}");
            nodes.push(node(&id, NodeType::Person, &format!("Leaf {i}")));
            // bidirectional: leaf-to-leaf shortest paths run through the hub
            edges.push(edge("person:hub", &id, "affiliated_with", "unverified", "gossip"));
            edges.push(edge(&id, "person:hub", "affiliated_with", "unverified", "gossip"));
        }
        let s = GraphStore::from_parts(nodes, edges);
        let b = betweenness(&s);
        assert_eq!(b[0].0, "person:hub");
        assert!(b[0].1 > 0.0);
        let vs = leverage_verdicts(&s, 5);
        let hub = vs.iter().find(|v| v.subject.starts_with("person:hub")).unwrap();
        assert_eq!(hub.verdict, ClaimVerdict::Unknown);
    }

    // 6. Jurisdiction-layer gap hiding a pressure path. The real route
    // a -> p -> c crosses technical/market layers; the jurisdictional
    // layer's induced subgraph is a single node. Misleading reading: "no
    // jurisdictional single point of failure" as "no pressure path".
    // Guard: the asymmetry is detectable — whole-graph friction names p
    // while the layer reports nothing — and the layer verdict is absent,
    // not SOURCED-clean.
    #[test]
    fn layer_gap_does_not_hide_whole_graph_friction() {
        let s = GraphStore::from_parts(
            vec![
                node("company:a", NodeType::Company, "A"),
                node("product:p", NodeType::Product, "P"),
                node("channel:c", NodeType::Channel, "C"),
            ],
            vec![
                edge("company:a", "product:p", "owns", "confirmed", "filing"),
                edge("product:p", "channel:c", "powers", "confirmed", "filing"),
            ],
        );
        let cuts = cut_vertices(&s);
        assert_eq!(cuts, vec!["product:p".to_string()]);
        // jurisdictional layer: single node, honestly reports no SPOF
        assert!(layer_cut_vertices(&s, Layer::Jurisdictional).is_empty());
        // the guard: whole-graph friction verdict exists and is SOURCED,
        // so "layer clean" can never be misread as "graph clean"
        let vs = friction_verdicts(&s, &cuts);
        assert_eq!(vs.len(), 1);
        assert_eq!(vs[0].verdict, ClaimVerdict::Sourced);
        // and a pressure path visibly crosses the gap
        let p = shortest_path(&s, "company:a", "channel:c").unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(path_verdict(&s, &p).verdict, ClaimVerdict::Sourced);
    }

    // 7. Disconnected components. Two separate chains: each middle is a
    // cut vertex *of its component*. Misleading reading: betweenness
    // scores compared across components as if one ranking. Guard:
    // per-component cuts are found; verdicts rest on incident edges only.
    #[test]
    fn disconnected_components_analyzed_per_component() {
        let s = GraphStore::from_parts(
            vec![
                node("company:a", NodeType::Company, "A"),
                node("company:b", NodeType::Company, "B"),
                node("company:c", NodeType::Company, "C"),
                node("company:x", NodeType::Company, "X"),
                node("company:y", NodeType::Company, "Y"),
                node("company:z", NodeType::Company, "Z"),
            ],
            vec![
                edge("company:a", "company:b", "owns", "confirmed", "filing"),
                edge("company:b", "company:c", "owns", "confirmed", "filing"),
                edge("company:x", "company:y", "owns", "likely", "press"),
                edge("company:y", "company:z", "owns", "likely", "press"),
            ],
        );
        let mut cuts = cut_vertices(&s);
        cuts.sort();
        assert_eq!(cuts, vec!["company:b".to_string(), "company:y".to_string()]);
        // no path crosses components: the ranking never mixes them
        assert!(shortest_path(&s, "company:a", "company:z").is_none());
        let vs = friction_verdicts(&s, &cuts);
        assert!(vs.iter().all(|v| v.verdict == ClaimVerdict::Sourced));
    }

    // 8. Confidence conflict on parallel edges. a->b "owns" confirmed vs
    // a->b "threatens" speculative. Misleading reading: shortest path
    // a->b (1 hop) presented as a SOURCED pressure claim. Guard: the path
    // verdict is INFERRED over the mixed edge set, naming the split.
    #[test]
    fn confidence_conflict_forces_inferred_path() {
        let s = GraphStore::from_parts(
            vec![
                node("person:a", NodeType::Person, "A"),
                node("company:b", NodeType::Company, "B"),
            ],
            vec![
                edge("person:a", "company:b", "owns", "confirmed", "filing"),
                edge("person:a", "company:b", "threatens", "speculative", "rumor"),
            ],
        );
        let p = shortest_path(&s, "person:a", "company:b").unwrap();
        assert_eq!(p.len(), 2);
        let v = path_verdict(&s, &p);
        assert_eq!(v.verdict, ClaimVerdict::Inferred);
        assert!(v.reason.contains("1/2"));
    }

    // 9. Single-source leverage claim. Star center's every edge comes from
    // one blog. Misleading reading: "top leverage point" as an
    // established fact. Guard: WARN names the single source; verdict is at
    // best INFERRED (edges confirmed? no — make them likely so the badge
    // is INFERRED-via-single-source... actually likely edges give SOURCED
    // by the bucket rule; the WARN is the guard here).
    #[test]
    fn single_source_leverage_claim_is_warned() {
        let mut nodes = vec![node("person:hub", NodeType::Person, "Hub")];
        let mut edges = vec![];
        for i in 0..4 {
            let id = format!("person:m{i}");
            nodes.push(node(&id, NodeType::Person, &format!("M {i}")));
            edges.push(edge("person:hub", &id, "leads", "likely", "blog-x"));
        }
        let s = GraphStore::from_parts(nodes, edges);
        let b = betweenness(&s);
        assert_eq!(b[0].0, "person:hub");
        let warns = analytic_warnings(&s);
        assert!(warns
            .iter()
            .any(|w| w.contains("single source") && w.contains("blog-x")));
    }

    // 10. Speculative node feeding the analytics. The hub declares
    // speculative confidence in its own attrs. Misleading reading: hub
    // ranked top leverage, quoted without qualification. Guard: WARN names
    // the speculative node touching the top-leverage analytic.
    #[test]
    fn speculative_node_feeding_analytics_is_warned() {
        let s = GraphStore::from_parts(
            vec![
                node_conf("person:hub", NodeType::Person, "Hub", "speculative"),
                node("person:a", NodeType::Person, "A"),
                node("person:b", NodeType::Person, "B"),
            ],
            vec![
                edge("person:a", "person:hub", "affiliated_with", "confirmed", "filing"),
                edge("person:hub", "person:b", "affiliated_with", "confirmed", "filing"),
            ],
        );
        let b = betweenness(&s);
        assert_eq!(b[0].0, "person:hub");
        let warns = analytic_warnings(&s);
        assert!(warns
            .iter()
            .any(|w| w.contains("person:hub") && w.contains("speculative")));
    }

    // 11. Triangle: no cut vertex, symmetric betweenness. Misleading
    // reading: "no frictions" quoted as robustness. Guard: verdicts are
    // SOURCED (all confirmed) — the honesty here is that SOURCED "none"
    // is a real claim, unlike the empty-org UNKNOWN.
    #[test]
    fn triangle_no_cuts_is_sourced_none() {
        let s = GraphStore::from_parts(
            vec![
                node("company:x", NodeType::Company, "X"),
                node("company:y", NodeType::Company, "Y"),
                node("company:z", NodeType::Company, "Z"),
            ],
            vec![
                edge("company:x", "company:y", "owns", "confirmed", "filing"),
                edge("company:y", "company:z", "owns", "confirmed", "filing"),
                edge("company:z", "company:x", "owns", "confirmed", "filing"),
            ],
        );
        assert!(cut_vertices(&s).is_empty());
        let vs = leverage_verdicts(&s, 3);
        assert!(vs.iter().all(|v| v.verdict == ClaimVerdict::Sourced));
    }

    // 12. Path through speculative-only edges. A 2-hop path exists but
    // every hop is speculative. Misleading reading: "pressure path found"
    // as actionable. Guard: UNKNOWN — insufficient to source the claim,
    // however short the path.
    #[test]
    fn speculative_only_path_is_unknown() {
        let s = GraphStore::from_parts(
            vec![
                node("person:a", NodeType::Person, "A"),
                node("person:b", NodeType::Person, "B"),
                node("person:c", NodeType::Person, "C"),
            ],
            vec![
                edge("person:a", "person:b", "likely_alt_of", "speculative", "rumor"),
                edge("person:b", "person:c", "likely_alt_of", "speculative", "rumor"),
            ],
        );
        let p = shortest_path(&s, "person:a", "person:c").unwrap();
        assert_eq!(p.len(), 3);
        let v = path_verdict(&s, &p);
        assert_eq!(v.verdict, ClaimVerdict::Unknown);
        assert!(v.reason.contains("insufficient to source"));
    }

    // 13 (property). Betweenness determinism: same graph, repeated runs,
    // identical scores and order. A nondeterministic analytic could not
    // be content-addressed.
    #[test]
    fn betweenness_is_deterministic_across_runs() {
        let s = GraphStore::from_parts(
            vec![
                node("company:a", NodeType::Company, "A"),
                node("company:b", NodeType::Company, "B"),
                node("company:c", NodeType::Company, "C"),
                node("company:d", NodeType::Company, "D"),
            ],
            vec![
                edge("company:a", "company:b", "owns", "confirmed", "filing"),
                edge("company:b", "company:c", "owns", "confirmed", "filing"),
                edge("company:a", "company:d", "owns", "confirmed", "filing"),
                edge("company:d", "company:c", "owns", "confirmed", "filing"),
            ],
        );
        let r1 = betweenness(&s);
        let r2 = betweenness(&s);
        assert_eq!(r1, r2);
    }

    // 14 (property). Cut-vertex completeness on a barbell: two triangles
    // joined by a bridge node attached at l0/r0. The articulation points
    // are bridge, l0, r0 — the attachment points are genuine cuts (each
    // triangle hangs off its attachment node), and no triangle-interior
    // node is one. No false positives, no false negatives.
    #[test]
    fn barbell_cuts_are_bridge_and_attachments() {
        let mut nodes = vec![];
        let mut edges = vec![];
        for t in ["l", "r"] {
            for i in 0..3 {
                let id = format!("company:{t}{i}");
                nodes.push(node(&id, NodeType::Company, &id));
            }
            let ids: Vec<String> =
                (0..3).map(|i| format!("company:{t}{i}")).collect();
            edges.push(edge(&ids[0], &ids[1], "owns", "confirmed", "filing"));
            edges.push(edge(&ids[1], &ids[2], "owns", "confirmed", "filing"));
            edges.push(edge(&ids[2], &ids[0], "owns", "confirmed", "filing"));
        }
        nodes.push(node("company:bridge", NodeType::Company, "Bridge"));
        edges.push(edge("company:l0", "company:bridge", "owns", "confirmed", "filing"));
        edges.push(edge("company:bridge", "company:r0", "owns", "confirmed", "filing"));
        let s = GraphStore::from_parts(nodes, edges);
        assert_eq!(
            cut_vertices(&s),
            vec![
                "company:bridge".to_string(),
                "company:l0".to_string(),
                "company:r0".to_string()
            ]
        );
        let vs = friction_verdicts(&s, &cut_vertices(&s));
        assert!(vs.iter().all(|v| v.verdict == ClaimVerdict::Sourced));
    }
}
