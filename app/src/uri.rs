//! ペアリング URI（`dsbot://pair?...`）の解析と生成。link.js の `parsePairingUri` と同じ検証。

use anyhow::{bail, ensure, Result};
use url::Url;

use crate::util::device_id_for;

pub const PAIRING_SCHEME: &str = "dsbot";
const MAX_NAME: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct PairingOffer {
    pub server: String,
    pub host_device_id: String,
    pub host_key: String,
    pub code: String,
    pub name: String,
}

pub fn parse_pairing_uri(uri: &str) -> Result<PairingOffer> {
    let url = Url::parse(uri).map_err(|_| anyhow::anyhow!("this is not a DS Bot pairing code"))?;
    if url.scheme() != PAIRING_SCHEME || url.host_str() != Some("pair") {
        bail!("this is not a DS Bot pairing code");
    }
    let params: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
    if params.get("v").map(String::as_str) != Some("1") {
        bail!("this is not a DS Bot pairing code");
    }
    let field = |name: &str| -> Result<String> {
        match params.get(name) {
            Some(value) if !value.is_empty() => Ok(value.clone()),
            _ => bail!("the pairing code has no {name}"),
        }
    };
    let server = field("server")?;
    let parsed_server = Url::parse(&server).map_err(|_| anyhow::anyhow!("the pairing code names an invalid Server"))?;
    ensure!(
        matches!(parsed_server.scheme(), "ws" | "wss"),
        "the pairing code names an invalid Server"
    );
    let host_device_id = field("host")?;
    let host_key = field("key")?;
    let code = field("code")?;
    match params.get("device").map(String::as_str) {
        None | Some("") => {}
        Some("browser") => bail!(
            "browser 種別のペアリング QR は使えません（state/send が制限されます。phone 用の QR を読み取ってください）"
        ),
        Some("phone") => {}
        Some(_) => bail!("the pairing device is invalid"),
    }
    let name: String = params
        .get("name")
        .map(|value| value.chars().take(MAX_NAME).collect())
        .unwrap_or_default();
    if !host_key.is_empty() {
        let expected = device_id_for(&host_key)?;
        ensure!(
            expected == host_device_id,
            "the pairing code does not match its computer"
        );
    }
    Ok(PairingOffer {
        server,
        host_device_id,
        host_key,
        code,
        name,
    })
}

#[allow(dead_code)] // 第 2 段の GUI（QR 発行）で使う
/// link.js の `pairingUri` と同じ並び・同じエスケープで組み立てる（テストと将来の GUI 用）。
pub fn build_pairing_uri(offer: &PairingOffer) -> String {
    let mut url = Url::parse("dsbot://pair").expect("static url");
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("v", "1");
        query.append_pair("server", &offer.server);
        query.append_pair("host", &offer.host_device_id);
        query.append_pair("key", &offer.host_key);
        query.append_pair("code", &offer.code);
        query.append_pair("name", &offer.name);
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST_KEY: &str = "B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw";
    const HOST_ID: &str = "d-qqj_9wO1CyKX9PbhNQj3JA";

    #[test]
    fn parse_and_build_fixed_vector() {
        // link.js の pairingUri が出した値。
        let uri = "dsbot://pair?v=1&server=wss%3A%2F%2Frelay.example%2Fsecret%2Fv1%2Flink&host=d-qqj_9wO1CyKX9PbhNQj3JA&key=B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw&code=CODE123&name=%E3%83%86%E3%82%B9%E3%83%88%E6%A9%9F";
        let offer = parse_pairing_uri(uri).unwrap();
        assert_eq!(offer.server, "wss://relay.example/secret/v1/link");
        assert_eq!(offer.host_device_id, HOST_ID);
        assert_eq!(offer.host_key, HOST_KEY);
        assert_eq!(offer.code, "CODE123");
        assert_eq!(offer.name, "テスト機");
        assert_eq!(build_pairing_uri(&offer), uri);
    }

    #[test]
    fn rejects_wrong_device_id() {
        let uri = format!("dsbot://pair?v=1&server=wss%3A%2F%2Frelay.example%2Fv1%2Flink&host=d-wrong&key={HOST_KEY}&code=CODE123");
        assert!(parse_pairing_uri(&uri).is_err());
    }

    #[test]
    fn rejects_bad_server_scheme() {
        let uri = format!("dsbot://pair?v=1&server=https%3A%2F%2Frelay.example%2Fv1%2Flink&host={HOST_ID}&key={HOST_KEY}&code=CODE123");
        assert!(parse_pairing_uri(&uri).is_err());
    }

    #[test]
    fn rejects_missing_code() {
        let uri = format!("dsbot://pair?v=1&server=wss%3A%2F%2Frelay.example%2Fv1%2Flink&host={HOST_ID}&key={HOST_KEY}");
        assert!(parse_pairing_uri(&uri).is_err());
    }

    #[test]
    fn rejects_other_uri() {
        assert!(parse_pairing_uri("https://example.com").is_err());
        assert!(parse_pairing_uri("dsbot://other?v=1").is_err());
    }
}
