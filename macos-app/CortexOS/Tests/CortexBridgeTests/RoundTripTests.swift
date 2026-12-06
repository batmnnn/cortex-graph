import XCTest
import CortexBridge

final class RoundTripTests: XCTestCase {
    func testWindowSnapshotRoundTrip() throws {
        let json = """
        {
          "bundle_id": "company.thebrowser.Browser",
          "app_name": "Arc",
          "window_title": "Speculative decoding",
          "source_locator": "https://example.com/paper",
          "role": "focused",
          "capture_tier": "ax_tree",
          "dwell_sec": 40,
          "switch_count": 2,
          "is_private_window": false,
          "selected_text": "rejection sampling",
          "viewport_text": "Modified rejection sampling keeps the target distribution exact.",
          "observed_at_ms": 1733500000000
        }
        """.data(using: .utf8)!
        let snapshot = try CortexJSON.decode(WindowSnapshot.self, from: json)
        XCTAssertEqual(snapshot.bundleId, "company.thebrowser.Browser")
        XCTAssertEqual(snapshot.role, .focused)
        XCTAssertEqual(snapshot.captureTier, .axTree)
        XCTAssertEqual(snapshot.captureTier.displayTitle, "AXUIElement")
        let encoded = try CortexJSON.encode(snapshot)
        let again = try CortexJSON.decode(WindowSnapshot.self, from: encoded)
        XCTAssertEqual(again, snapshot)
    }

    func testProtocolNodeAndIngestOutcome() throws {
        let node = try CortexJSON.decode(NodeRecord.self, from: nodeJSON(type: "protocol"))
        XCTAssertEqual(node.nodeType, .protocolType)
        XCTAssertEqual(node.nodeType.rawValue, "protocol")
        XCTAssertEqual(node.lifecycleState, .frontier)
        XCTAssertEqual(node.masteryState, .encountered)
        let encoded = try CortexJSON.encode(node)
        let object = try JSONSerialization.jsonObject(with: encoded) as? [String: Any]
        XCTAssertEqual(object?["node_type"] as? String, "protocol")
        XCTAssertEqual(object?["canonical_key"] as? String, "protocol::http")

        let outcomeJSON = """
        {
          "blocked_reason": null,
          "active_session_id": "sess-1",
          "raw_token_count": 128,
          "stage1_candidate_spans": [
            {
              "phrase": "HTTP/3",
              "normalized": "http/3",
              "zipf_rarity": 0.8,
              "context_sentence": "HTTP/3 runs over QUIC.",
              "was_highlighted": true
            }
          ],
          "promoted_or_updated": [],
          "suppressed_mastered_ids": ["n-old"]
        }
        """.data(using: .utf8)!
        let outcome = try CortexJSON.decode(IngestOutcome.self, from: outcomeJSON)
        XCTAssertEqual(outcome.rawTokenCount, 128)
        XCTAssertEqual(outcome.stage1CandidateSpans.count, 1)
        XCTAssertEqual(outcome.promotedOrUpdated.count, 0)
        XCTAssertEqual(outcome.suppressedMasteredIds, ["n-old"])
    }

    func testGraphRecords() throws {
        let edgeJSON = """
        {
          "edge_id": "e1",
          "source_node_id": "n1",
          "target_node_id": "n2",
          "relation_type": "prerequisite_of",
          "weight": 0.9,
          "confidence": 0.8,
          "provenance": "mlx_local",
          "rationale": "HTTP sits under QUIC.",
          "co_occurrence_count": 3,
          "first_seen_at": 1733000000000,
          "last_seen_at": 1733500000000
        }
        """.data(using: .utf8)!
        let edge = try CortexJSON.decode(EdgeRecord.self, from: edgeJSON)
        XCTAssertEqual(edge.relationType, .prerequisiteOf)
        XCTAssertEqual(edge.provenance, .mlxLocal)

        let nodeData = nodeJSON(type: "concept")
        let neighborhoodJSON = """
        {
          "center": \(String(data: nodeData, encoding: .utf8)!),
          "neighbors": [],
          "edges": [],
          "reading_items": [],
          "recent_observations": [],
          "aliases": []
        }
        """.data(using: .utf8)!
        let neighborhood = try CortexJSON.decode(GraphNeighborhood.self, from: neighborhoodJSON)
        XCTAssertEqual(neighborhood.center.nodeId, "n1")
        XCTAssertTrue(neighborhood.aliases.isEmpty)

        let bridgeJSON = """
        {
          "node": \(String(data: nodeData, encoding: .utf8)!),
          "betweenness_score": 0.66,
          "connected_clusters": ["networking", "security"],
          "bridge_rationale": "Connects two clusters in the vault."
        }
        """.data(using: .utf8)!
        let bridge = try CortexJSON.decode(BridgeOpportunity.self, from: bridgeJSON)
        XCTAssertEqual(bridge.connectedClusters, ["networking", "security"])

        let debtJSON = """
        {
          "node": \(String(data: nodeData, encoding: .utf8)!),
          "debt_score": 0.71,
          "reason": "Seen often, never promoted."
        }
        """.data(using: .utf8)!
        let debt = try CortexJSON.decode(KnowledgeDebtItem.self, from: debtJSON)
        XCTAssertEqual(debt.reason, "Seen often, never promoted.")

        let auditJSON = """
        {
          "audit_id": "a1",
          "provider": "anthropic",
          "model_name": "claude",
          "node_id": "n1",
          "payload_json": "{\\"prompt\\":\\"hello\\"}",
          "input_tokens": 20,
          "output_tokens": 10,
          "estimated_cost_usd": 0.0012,
          "sent_at": 1733500000000
        }
        """.data(using: .utf8)!
        let audit = try CortexJSON.decode(AuditEntryRecord.self, from: auditJSON)
        XCTAssertEqual(audit.inputTokens, 20)
        XCTAssertEqual(audit.estimatedCostUsd, 0.0012, accuracy: 0.00001)

        let stats = GraphStats(
            totalNodes: 12,
            promotedNodes: 3,
            frontierNodes: 4,
            radarNodes: 5,
            masteredNodes: 1,
            totalEdges: 9,
            totalSessions: 2,
            totalObservations: 30,
            monthlySpendUsd: 1.18,
            monthlyBudgetUsd: 5
        )
        let snapshot = FullGraphSnapshot(stats: stats, nodes: [try CortexJSON.decode(NodeRecord.self, from: nodeData)], edges: [edge], sessions: [])
        let snapshotData = try CortexJSON.encode(snapshot)
        let decoded = try CortexJSON.decode(FullGraphSnapshot.self, from: snapshotData)
        XCTAssertEqual(decoded.stats.monthlySpendUsd, 1.18, accuracy: 0.0001)
        XCTAssertEqual(decoded.edges.first?.relationType, .prerequisiteOf)
    }

    func testSearchFiltersNullsAndPreferencesDenylist() throws {
        let filtersJSON = """
        {"node_type":null,"lifecycle_state":null,"mastery_state":null,"domain_tag":null,"limit":25}
        """.data(using: .utf8)!
        let filters = try CortexJSON.decode(SearchFilters.self, from: filtersJSON)
        XCTAssertNil(filters.nodeType)
        XCTAssertNil(filters.domainTag)
        XCTAssertEqual(filters.limit, 25)

        var preferences = CortexPreferences.standard
        XCTAssertTrue(preferences.blockedBundleIds.contains("com.1password.1password"))
        XCTAssertTrue(preferences.blockedDomains.contains("*bank*"))
        XCTAssertTrue(preferences.blockedFilenamePatterns.contains(".env"))
        XCTAssertEqual(preferences.visionOcrEnabled, false)
        XCTAssertEqual(preferences.monthlyBudgetUsd, 5)
        preferences.shield[0].isEnabled = false
        preferences.customBlockedBundleIds = ["com.example.Secret"]
        preferences.rebuildDenylist()
        XCTAssertFalse(preferences.blockedBundleIds.contains("com.1password.1password"))
        XCTAssertTrue(preferences.blockedBundleIds.contains("com.example.Secret"))

        let encoded = try CortexJSON.encode(preferences)
        let object = try JSONSerialization.jsonObject(with: encoded) as? [String: Any]
        XCTAssertEqual((object?["vision_ocr_enabled"] as? NSNumber)?.boolValue, false)
        XCTAssertNotNil(object?["blocked_bundle_ids"])
        XCTAssertEqual((object?["monthly_budget_usd"] as? NSNumber)?.doubleValue, 5)
        XCTAssertEqual((object?["air_gapped"] as? NSNumber)?.boolValue, false)
    }

    func testObsidianDeepLink() {
        let url = ObsidianDeepLink.url(vaultPath: "/Users/a/Notes", relativeFile: "/Concepts/Foo.md")
        XCTAssertEqual(url?.scheme, "obsidian")
        XCTAssertEqual(url?.host, "open")
        let items = URLComponents(url: url!, resolvingAgainstBaseURL: false)?.queryItems
        XCTAssertEqual(items?.first { $0.name == "vault" }?.value, "Notes")
        XCTAssertEqual(items?.first { $0.name == "file" }?.value, "Concepts/Foo.md")
    }

    private func nodeJSON(type: String) -> Data {
        """
        {
          "node_id": "n1",
          "canonical_key": "protocol::http",
          "display_name": "HTTP",
          "node_type": "\(type)",
          "domain_tag": "networking",
          "sense_disambig": null,
          "summary_short": "The application protocol.",
          "vault_bridge_md": "Connects to [[QUIC]]",
          "lifecycle_state": "frontier",
          "mastery_state": "encountered",
          "pig_score": 0.82,
          "zipf_rarity": 0.4,
          "vault_distance": 0.7,
          "mastery_stability": 0.2,
          "mastery_score": 0.15,
          "sighting_count": 4,
          "distinct_apps_count": 2,
          "total_dwell_sec": 90,
          "vault_rel_path": "Concepts/HTTP.md",
          "human_zone_hash": null,
          "managed_zone_hash": null,
          "last_vault_sync_at": null,
          "enrichment_status": "none",
          "enriched_at": null,
          "first_seen_at": 1733000000000,
          "last_seen_at": 1733500000000,
          "last_reviewed_at": null,
          "created_at": 1733000000000,
          "updated_at": 1733500000000
        }
        """.data(using: .utf8)!
    }
}
