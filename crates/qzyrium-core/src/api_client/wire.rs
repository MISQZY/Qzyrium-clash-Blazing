use crate::models::{null_to_default, ConnectionItem, RuleItem};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct RuleRows {
    pub(super) rules: Option<Vec<RuleItem>>,
}

#[derive(Deserialize)]
pub(super) struct ProxyRows {
    #[serde(default)]
    pub(super) proxies: BTreeMap<String, ProxyRow>,
}

#[derive(Deserialize)]
pub(super) struct DelaySample {
    pub(super) delay: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct ProxyRow {
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) now: Option<String>,
    pub(super) fixed: Option<String>,
    pub(super) all: Option<Vec<String>>,
    pub(super) history: Option<Vec<DelaySample>>,
    pub(super) icon: Option<String>,
    pub(super) udp: bool,
    pub(super) hidden: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ConnectionRows {
    pub(super) download_total: u64,
    pub(super) upload_total: u64,
    pub(super) connections: Option<Vec<ApiConnection>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawConnectionMetadata {
    #[serde(deserialize_with = "null_to_default")]
    host: String,
    #[serde(deserialize_with = "null_to_default")]
    sniff_host: String,
    #[serde(deserialize_with = "null_to_default")]
    network: String,
    #[serde(rename = "type", deserialize_with = "null_to_default")]
    conn_type: String,
    #[serde(rename = "destinationIP", deserialize_with = "null_to_default")]
    destination_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    destination_port: String,
    #[serde(deserialize_with = "null_to_default")]
    remote_destination: String,
    #[serde(rename = "destinationIPASN", deserialize_with = "null_to_default")]
    destination_ip_asn: String,
    #[serde(rename = "destinationGeoIP", deserialize_with = "null_to_default")]
    destination_geoip: Vec<String>,
    #[serde(rename = "sourceIP", deserialize_with = "null_to_default")]
    source_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    source_port: String,
    #[serde(rename = "inboundIP", deserialize_with = "null_to_default")]
    inbound_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_port: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_name: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_user: String,
    #[serde(deserialize_with = "null_to_default")]
    process: String,
    #[serde(deserialize_with = "null_to_default")]
    process_path: String,
    #[serde(deserialize_with = "null_to_default")]
    dns_mode: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawApiConnection {
    #[serde(deserialize_with = "null_to_default")]
    id: String,
    #[serde(deserialize_with = "null_to_default")]
    metadata: RawConnectionMetadata,
    #[serde(deserialize_with = "null_to_default")]
    upload: u64,
    #[serde(deserialize_with = "null_to_default")]
    download: u64,
    #[serde(deserialize_with = "null_to_default")]
    rule: String,
    #[serde(deserialize_with = "null_to_default")]
    rule_payload: String,
    #[serde(deserialize_with = "null_to_default")]
    start: String,
    #[serde(deserialize_with = "null_to_default")]
    chains: Vec<String>,
}

// Decode directly into typed structs without intermediate serde_json::Value allocations.
#[derive(Deserialize)]
#[serde(from = "RawApiConnection")]
pub(super) struct ApiConnection(pub(super) ConnectionItem);

impl From<RawApiConnection> for ApiConnection {
    fn from(raw: RawApiConnection) -> Self {
        let m = raw.metadata;
        let destination = if m.destination_port.is_empty() {
            m.destination_ip.clone()
        } else {
            format!("{}:{}", m.destination_ip, m.destination_port)
        };
        Self(ConnectionItem {
            id: raw.id,
            host: m.host,
            network: m.network,
            upload: raw.upload,
            download: raw.download,
            destination,
            rule: raw.rule,
            chains: raw.chains,
            rule_payload: raw.rule_payload,
            start: raw.start,
            conn_type: m.conn_type,
            sniff_host: m.sniff_host,
            destination_ip: m.destination_ip,
            destination_port: m.destination_port,
            remote_destination: m.remote_destination,
            destination_ip_asn: m.destination_ip_asn,
            destination_geoip: m.destination_geoip,
            source_ip: m.source_ip,
            source_port: m.source_port,
            inbound_ip: m.inbound_ip,
            inbound_port: m.inbound_port,
            inbound_name: m.inbound_name,
            inbound_user: m.inbound_user,
            process: m.process,
            process_path: m.process_path,
            dns_mode: m.dns_mode,
        })
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    #[test]
    fn dashboard_and_details_share_counters_and_routes() {
        let json = r#"{"downloadTotal":50,"uploadTotal":10,"connections":[
          {"id":"a","download":40,"upload":10,"chains":["DE","EU"],"metadata":{"host":"example.org","destinationGeoIP":null}},
          {"id":"b","download":10,"chains":["DIRECT"],"metadata":{}}
        ]}"#;
        let usage: crate::UsageSnapshot = serde_json::from_str(json).unwrap();
        let full: ConnectionRows = serde_json::from_str(json).unwrap();
        assert_eq!(usage.download_total, full.download_total);
        assert_eq!(usage.upload_total, full.upload_total);
        let rows = usage.connections.unwrap();
        let mut details: Vec<_> = full.connections.unwrap().into_iter().map(|c| c.0).collect();
        assert_eq!(rows[0].chains.as_ref().unwrap(), &details[0].chains);
        assert_eq!(details[0].host, "example.org");
        let mut totals = crate::TrafficAccounting::default();
        totals.update_from_usage(&rows);
        details[0].download += 5;
        totals.update_from_connections(&details);
        assert_eq!(
            (totals.total_down, totals.vpn_down, totals.vpn_up),
            (55, 45, 10)
        );
        totals.reset();
        assert_eq!(totals.total_down, 0);
    }

    #[test]
    fn nullable_lists_and_rule_type() {
        let empty: ConnectionRows = serde_json::from_str(r#"{"connections":null}"#).unwrap();
        assert!(empty.connections.is_none());
        let proxies: ProxyRows = serde_json::from_str(
            r#"{"proxies":{"a":{"history":null,"all":null,"type":"Direct"}}}"#,
        )
        .unwrap();
        assert_eq!(proxies.proxies["a"].kind, "Direct");
        let rows: RuleRows =
            serde_json::from_str(r#"{"rules":[{"type":"Match","proxy":"DIRECT"}]}"#).unwrap();
        assert_eq!(rows.rules.unwrap()[0].rule_type, "Match");
    }
}
