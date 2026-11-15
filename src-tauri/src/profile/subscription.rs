use crate::profile::models::SubscriptionUserinfo;
use anyhow::{Context, Result};
use reqwest::header::HeaderMap;
use reqwest::Client;
use std::time::Duration;
use tracing::info;

pub struct SubscriptionResolver {
    client: Client,
    user_agent: String,
}

impl SubscriptionResolver {
    pub fn new(user_agent: Option<String>) -> Self {
        let ua = user_agent.unwrap_or_else(|| "ClashMeta/1.19.0".to_string());
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        Self { client, user_agent: ua }
    }

    pub async fn fetch(&self, url: &str) -> Result<(String, Option<SubscriptionUserinfo>)> {
        info!("Fetching subscription profile from: {}", url);
        let resp = self
            .client
            .get(url)
            .header("User-Agent", &self.user_agent)
            .send()
            .await
            .context("Failed to send subscription request")?;

        let headers = resp.headers().clone();
        let userinfo = Self::parse_userinfo(&headers);

        let body = resp.text().await.context("Failed to read subscription response body")?;
        Ok((body, userinfo))
    }

    fn parse_userinfo(headers: &HeaderMap) -> Option<SubscriptionUserinfo> {
        let header_val = headers.get("subscription-userinfo")?.to_str().ok()?;
        let mut upload = None;
        let mut download = None;
        let mut total = None;
        let mut expire = None;

        for part in header_val.split(';') {
            let mut pair = part.trim().splitn(2, '=');
            let key = pair.next()?.trim().to_lowercase();
            let val = pair.next()?.trim();

            match key.as_str() {
                "upload" => upload = val.parse::<u64>().ok(),
                "download" => download = val.parse::<u64>().ok(),
                "total" => total = val.parse::<u64>().ok(),
                "expire" => expire = val.parse::<u64>().ok(),
                _ => {}
            }
        }

        Some(SubscriptionUserinfo {
            upload,
            download,
            total,
            expire,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue};

    #[test]
    fn test_parse_subscription_userinfo() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "subscription-userinfo",
            HeaderValue::from_static("upload=1024; download=2048; total=10737418240; expire=1735689600"),
        );

        let userinfo = SubscriptionResolver::parse_userinfo(&headers).expect("parsed userinfo");
        assert_eq!(userinfo.upload, Some(1024));
        assert_eq!(userinfo.download, Some(2048));
        assert_eq!(userinfo.total, Some(10737418240));
        assert_eq!(userinfo.expire, Some(1735689600));
    }
}

