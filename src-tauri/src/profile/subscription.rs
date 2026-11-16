use crate::profile::{models::SubscriptionUserinfo, subscription_metadata::{parse_metadata, SubscriptionMetadata}};
use anyhow::{anyhow, bail, Context, Result};
use hmac::{Hmac, Mac};
use reqwest::{Client, Url};
use serde_json::Value;
use sha2::Sha256;
use std::{net::{IpAddr, SocketAddr}, path::PathBuf, time::Duration};

const MAX_BODY: usize = 15 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct DownloadOptions {
    pub user_agent: Option<String>,
    pub proxy_port: Option<u16>,
    pub send_hwid: bool,
    pub controller: Option<(u16, Option<String>)>,
}

pub struct SubscriptionDownload {
    pub content: String,
    pub metadata: SubscriptionMetadata,
    pub send_hwid: bool,
}

pub struct SubscriptionResolver {
    user_agent: String,
    data_dir: Option<PathBuf>,
    identity_lock: std::sync::Mutex<()>,
    #[cfg(test)]
    allow_test_loopback: bool,
}

impl SubscriptionResolver {
    pub fn new(user_agent: Option<String>) -> Self {
        Self { user_agent: user_agent.unwrap_or_else(|| "clash.meta/qzyrium".into()), data_dir: None,
            identity_lock: std::sync::Mutex::new(()),
            #[cfg(test)] allow_test_loopback: false }
    }

    pub fn with_data_dir(mut self, path: PathBuf) -> Self { self.data_dir = Some(path); self }

    #[cfg(test)]
    pub(crate) fn allow_test_loopback(mut self) -> Self { self.allow_test_loopback = true; self }

    pub async fn fetch(&self, url: &str) -> Result<(String, Option<SubscriptionUserinfo>)> {
        let result = self.download(url, DownloadOptions::default()).await?;
        if let Some(status) = result.metadata.device_status { bail!("Subscription device status: {}", status); }
        Ok((result.content, result.metadata.user_info))
    }

    pub async fn download(&self, raw: &str, options: DownloadOptions) -> Result<SubscriptionDownload> {
        tokio::time::timeout(Duration::from_secs(15), self.download_inner(raw, options)).await
            .map_err(|_| anyhow!("Subscription request timed out"))?
    }

    async fn download_inner(&self, raw: &str, options: DownloadOptions) -> Result<SubscriptionDownload> {
        let mut target = Url::parse(raw).map_err(|_| anyhow!("Invalid subscription URL"))?;
        self.validate_url(&target)?;
        let origin = target.origin();
        let mut send_hwid = options.send_hwid;
        let mut redirects = 0;
        loop {
            self.validate_url(&target)?;
            let addresses = self.resolve_target(&target, options.controller.as_ref().filter(|_| options.proxy_port.is_some())).await?;
            if addresses.is_empty() || addresses.iter().any(|address| !self.allowed_address(address.ip())) {
                bail!("Subscription address is blocked or could not be resolved");
            }
            let hostname = target.host_str().context("Invalid subscription host")?.trim_matches(['[', ']']);
            let mut builder = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15));
            if hostname.parse::<IpAddr>().is_err() { builder = builder.resolve_to_addrs(hostname, &addresses); }
            if let Some(port) = options.proxy_port {
                if port == 0 { bail!("Invalid subscription proxy port"); }
                // SOCKS5 (without h) uses the pinned local DNS answers while TLS
                // still verifies the original hostname and sends its original SNI.
                builder = builder.proxy(reqwest::Proxy::all(format!("socks5://127.0.0.1:{}", port)).map_err(|_| anyhow!("Invalid subscription proxy"))?);
            }
            let client = builder.build().map_err(|_| anyhow!("Cannot initialize subscription transport"))?;
            let mut request = client.get(target.clone()).header("User-Agent", options.user_agent.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or(&self.user_agent));
            if send_hwid && target.origin() == origin {
                request = request.header("x-hwid", self.device_identity(&origin.ascii_serialization())?)
                    .header("x-device-os", if cfg!(windows) { "Windows" } else if cfg!(target_os="macos") { "macOS" } else { "Linux" });
            }
            let mut response = request.send().await.map_err(transport_error)?;
            let status = response.status();
            if [301, 302, 303, 307, 308].contains(&status.as_u16()) {
                if redirects >= 5 { bail!("Too many subscription redirects"); }
                let location = response.headers().get("location").and_then(|value| value.to_str().ok()).context("Invalid subscription redirect")?;
                let next = target.join(location).map_err(|_| anyhow!("Invalid subscription redirect URL"))?;
                if target.scheme() == "https" && next.scheme() != "https" { bail!("Insecure subscription redirect is blocked"); }
                redirects += 1;
                target = next;
                continue;
            }
            let metadata = parse_metadata(response.headers(), "");
            if metadata.device_status.as_deref() == Some("required") && !send_hwid && target.origin() == origin {
                send_hwid = true;
                continue;
            }
            if metadata.device_status.is_some() {
                return Ok(SubscriptionDownload { content: String::new(), metadata, send_hwid });
            }
            if !status.is_success() { bail!("Subscription server returned HTTP {}", status.as_u16()); }
            if response.content_length().is_some_and(|length| length > MAX_BODY as u64) { bail!("Subscription exceeds 15 MiB size limit"); }
            let headers = response.headers().clone();
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
                if body.len() + chunk.len() > MAX_BODY { bail!("Subscription exceeds 15 MiB size limit"); }
                body.extend_from_slice(&chunk);
            }
            let content = String::from_utf8(body).map_err(|_| anyhow!("Subscription is not valid UTF-8"))?;
            let metadata = parse_metadata(&headers, &content);
            return Ok(SubscriptionDownload { content, metadata, send_hwid });
        }
    }

    fn allowed_address(&self, address: IpAddr) -> bool {
        #[cfg(test)]
        if self.allow_test_loopback && address.is_loopback() { return true; }
        is_allowed_address(address)
    }

    pub fn validate_url(&self, target: &Url) -> Result<()> {
        if !["http", "https"].contains(&target.scheme()) { bail!("Subscription URL must use HTTP or HTTPS"); }
        let host = target.host_str().context("Invalid subscription hostname")?.trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
        if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") { bail!("Local subscription services are blocked"); }
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !self.allowed_address(ip) { bail!("Local subscription services are blocked"); }
        }
        Ok(())
    }

    async fn resolve_target(&self, target: &Url, controller: Option<&(u16, Option<String>)>) -> Result<Vec<SocketAddr>> {
        let hostname = target.host_str().context("Invalid subscription hostname")?.trim_matches(['[', ']']);
        let port = target.port_or_known_default().context("Invalid subscription port")?;
        if let Ok(ip) = hostname.parse::<IpAddr>() { return Ok(vec![SocketAddr::new(ip, port)]); }
        if let Some((controller_port, secret)) = controller {
            let client = Client::builder().no_proxy().timeout(Duration::from_secs(10)).build()?;
            let mut addresses = Vec::new();
            let mut disabled = false;
            for kind in ["A", "AAAA"] {
                let mut request = client.get(format!("http://127.0.0.1:{}/dns/query", controller_port)).query(&[("name", hostname), ("type", kind)]);
                if let Some(secret) = secret { request = request.bearer_auth(secret); }
                let response = request.send().await.map_err(|_| anyhow!("Subscription DNS lookup through core failed"))?;
                let status = response.status();
                let body: Value = serde_json::from_slice(&limited_body(response, 64 * 1024).await?)
                    .map_err(|_| anyhow!("Invalid subscription DNS response"))?;
                if status.as_u16() == 500 && body["message"] == "DNS section is disabled" { disabled = true; break; }
                if !status.is_success() || body["Status"].as_u64().is_some_and(|status| status != 0) { bail!("Subscription DNS lookup through core failed"); }
                if let Some(answers) = body["Answer"].as_array() {
                    for answer in answers {
                        if ![1, 28].contains(&answer["type"].as_u64().unwrap_or(0)) { continue; }
                        let ip: IpAddr = answer["data"].as_str().context("Invalid subscription DNS answer")?.parse().map_err(|_| anyhow!("Invalid subscription DNS answer"))?;
                        if (answer["type"] == 1) != ip.is_ipv4() { bail!("Invalid subscription DNS answer family"); }
                        addresses.push(SocketAddr::new(ip, port));
                    }
                }
            }
            if !disabled { return Ok(addresses); }
        }
        tokio::net::lookup_host((hostname, port)).await.map(|addresses| addresses.collect()).map_err(|_| anyhow!("Subscription DNS lookup failed"))
    }

    pub fn device_identity(&self, origin: &str) -> Result<String> {
        use std::io::Write;
        let _identity = self.identity_lock.lock().unwrap();
        let dir = self.data_dir.as_ref().context("Subscription device identity storage is unavailable")?;
        std::fs::create_dir_all(dir)?;
        let path = dir.join("subscription-device-id");
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        match options.open(&path) {
            Ok(mut file) => {
                let mut bytes = [0u8; 32];
                getrandom::fill(&mut bytes).map_err(|_| anyhow!("Cannot generate subscription device identity"))?;
                let seed: String = bytes.iter().map(|byte| format!("{:02x}", byte)).collect();
                file.write_all(seed.as_bytes())?;
                file.sync_all()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let seed = std::fs::read_to_string(path)?;
        let seed = seed.trim();
        if seed.len() != 64 || !seed.bytes().all(|byte| byte.is_ascii_hexdigit()) { bail!("Invalid local subscription identity"); }
        let origin = Url::parse(origin).map_err(|_| anyhow!("Invalid subscription identity origin"))?.origin().ascii_serialization();
        let mut mac = Hmac::<Sha256>::new_from_slice(seed.as_bytes()).map_err(|_| anyhow!("Invalid local subscription identity"))?;
        mac.update(origin.as_bytes());
        Ok(mac.finalize().into_bytes().iter().map(|byte| format!("{:02x}", byte)).collect())
    }
}

fn transport_error(error: reqwest::Error) -> anyhow::Error {
    // Never expose reqwest errors: their message/source can include provider
    // credentials, URL paths, query tokens or request headers.
    anyhow!(if error.is_timeout() { "Subscription request timed out" } else { "Subscription network or TLS request failed" })
}

async fn limited_body(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|length| length > limit as u64) { bail!("Subscription response exceeds size limit"); }
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(transport_error)? {
        if bytes.len()+chunk.len()>limit {bail!("Subscription response exceeds size limit");}
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};

    fn response(status: &str, headers: &str, body: &str) -> String {
        let length = if headers.contains("Content-Length:") { String::new() } else { format!("Content-Length: {}\r\n",body.len()) };
        format!("HTTP/1.1 {}\r\n{}{}Connection: close\r\n\r\n{}",status,headers,length,body)
    }
    async fn server(responses: Vec<String>) -> (SocketAddr, tokio::task::JoinHandle<Vec<String>>) {
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address=listener.local_addr().unwrap();
        let task=tokio::spawn(async move {
            let mut requests=Vec::new();
            for response in responses {
                let (mut stream,_)=listener.accept().await.unwrap();
                let mut request=Vec::new();
                while !request.windows(4).any(|bytes|bytes==b"\r\n\r\n") {
                    let mut bytes=[0;1024];let count=stream.read(&mut bytes).await.unwrap();
                    if count==0{break;}request.extend_from_slice(&bytes[..count]);
                }
                requests.push(String::from_utf8(request).unwrap());
                let _=stream.write_all(response.as_bytes()).await;
            }
            requests
        });
        (address,task)
    }
    fn test_resolver(dir: &std::path::Path) -> SubscriptionResolver {
        let mut resolver=SubscriptionResolver::new(None).with_data_dir(dir.into());
        resolver.allow_test_loopback=true;
        resolver
    }

    #[test]
    fn url_and_address_policy_preserves_lan_and_blocks_local_services() {
        let resolver=SubscriptionResolver::new(None);
        for raw in ["file:///etc/passwd","http://localhost/sub","http://test.localhost/sub","http://test.local/sub","http://127.0.0.1/sub","http://169.254.169.254/sub","http://[::1]/sub","http://[::ffff:127.0.0.1]/sub"] {
            assert!(resolver.validate_url(&Url::parse(raw).unwrap()).is_err(),"must block {raw}");
        }
        for address in ["0.1.2.3","127.2.3.4","169.254.169.254","::","::1","fe80::1","::ffff:169.254.169.254"] {
            assert!(!is_allowed_address(address.parse().unwrap()));
        }
        for address in ["10.0.0.1","172.16.0.1","192.168.1.1","1.1.1.1","2001:db8::1"] {assert!(is_allowed_address(address.parse().unwrap()));}
    }

    #[test]
    fn identity_is_persistent_and_origin_scoped() {
        let dir=tempfile::tempdir().unwrap();
        let resolver=test_resolver(dir.path());
        let identity=resolver.device_identity("https://provider.example/private?token=secret").unwrap();
        assert_eq!(identity.len(),64);
        assert_eq!(identity,resolver.device_identity("https://provider.example/other").unwrap());
        assert_eq!(identity,test_resolver(dir.path()).device_identity("https://provider.example").unwrap());
        assert_ne!(identity,resolver.device_identity("https://another.example").unwrap());
        assert_ne!(identity,resolver.device_identity("https://provider.example:8443").unwrap());
        std::fs::write(dir.path().join("subscription-device-id"),"corrupt").unwrap();
        assert!(resolver.device_identity("https://provider.example").is_err());
    }

    #[tokio::test]
    async fn required_hwid_retries_once_and_returns_provider_metadata() {
        let body="proxies: []\nrules: [\"MATCH,DIRECT\"]\n";
        let (address,requests)=server(vec![
            response("401 Unauthorized","x-hwid-not-supported: true\r\n",""),
            response("200 OK","profile-title: base64:VGVzdCBQcm92aWRlcg==\r\nprofile-update-interval: 2\r\nsubscription-userinfo: upload=1024; malformed; total=4096; download=bad\r\nsupport-url: https://support.example/\r\n",body)
        ]).await;
        let dir=tempfile::tempdir().unwrap();
        let result=test_resolver(dir.path()).download(&format!("http://{}/sub",address),DownloadOptions::default()).await.unwrap();
        assert!(result.send_hwid);
        assert_eq!(result.content,body);
        assert_eq!(result.metadata.provider_name.as_deref(),Some("Test Provider"));
        assert_eq!(result.metadata.server_interval,Some(120));
        assert_eq!(result.metadata.user_info.unwrap().total,Some(4096));
        let requests=requests.await.unwrap();
        assert!(!requests[0].to_ascii_lowercase().contains("x-hwid:"));
        assert!(requests[1].to_ascii_lowercase().contains("x-hwid:"));
        assert!(requests[1].to_ascii_lowercase().contains("user-agent: clash.meta/qzyrium"));
    }

    #[tokio::test]
    async fn cross_origin_redirect_does_not_leak_device_identity() {
        let (second,second_requests)=server(vec![response("200 OK","","proxies: []")]).await;
        let (first,first_requests)=server(vec![response("302 Found",&format!("Location: http://{}/destination\r\n",second),"")]).await;
        let dir=tempfile::tempdir().unwrap();
        test_resolver(dir.path()).download(&format!("http://{}/private?token=secret",first),DownloadOptions{send_hwid:true,..Default::default()}).await.unwrap();
        assert!(first_requests.await.unwrap()[0].to_ascii_lowercase().contains("x-hwid:"));
        let second=second_requests.await.unwrap();
        assert!(!second[0].to_ascii_lowercase().contains("x-hwid:"));
        assert!(!second[0].contains("token=secret"));
    }

    #[tokio::test]
    async fn http_errors_size_limits_and_redirect_loops_fail_without_url_secrets() {
        let dir=tempfile::tempdir().unwrap();
        let resolver=test_resolver(dir.path());
        for reply in [response("403 Forbidden","","private body"),response("200 OK","Content-Length: 16777216\r\n","")] {
            let (address,requests)=server(vec![reply]).await;
            let error=resolver.download(&format!("http://{}/private?token=secret",address),DownloadOptions::default()).await.err().unwrap();
            assert!(!format!("{error:?}").contains("token=secret"));
            requests.await.unwrap();
        }
        let (address,requests)=server(vec![response("302 Found","Location: /again\r\n","");6]).await;
        let error=resolver.download(&format!("http://{}/again",address),DownloadOptions::default()).await.err().unwrap();
        assert!(error.to_string().contains("redirects"));
        assert_eq!(requests.await.unwrap().len(),6);
    }

    #[tokio::test]
    async fn socks_proxy_receives_the_pinned_ip_and_redirects_are_revalidated() {
        let (destination,request)=server(vec![response("302 Found","Location: http://127.0.0.1/private\r\n","")]).await;
        let (controller,dns_requests)=server(vec![
            response("200 OK","",r#"{"Status":0,"Answer":[{"type":1,"data":"198.51.100.17"}]}"#),
            response("200 OK","",r#"{"Status":0,"Answer":[]}"#)
        ]).await;
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port=listener.local_addr().unwrap().port();
        let proxy=tokio::spawn(async move {
            let (mut socket,_)=listener.accept().await.unwrap();
            let mut greeting=[0;2];socket.read_exact(&mut greeting).await.unwrap();assert_eq!(greeting[0],5);
            let mut methods=vec![0;greeting[1] as usize];socket.read_exact(&mut methods).await.unwrap();
            socket.write_all(&[5,0]).await.unwrap();
            let mut request=[0;10];socket.read_exact(&mut request).await.unwrap();
            assert_eq!(&request[..4],&[5,1,0,1],"SOCKS receives an IPv4 destination, never a hostname to resolve again");
            assert_eq!(&request[4..8],&[198,51,100,17]);
            assert_eq!(u16::from_be_bytes([request[8],request[9]]),destination.port());
            let mut upstream=tokio::net::TcpStream::connect(destination).await.unwrap();
            socket.write_all(&[5,0,0,1,127,0,0,1,0,0]).await.unwrap();
            let _=tokio::io::copy_bidirectional(&mut socket,&mut upstream).await;
        });
        let resolver=SubscriptionResolver::new(None);
        let error=resolver.download(&format!("http://provider.test:{}/sub",destination.port()),DownloadOptions{proxy_port:Some(proxy_port),controller:Some((controller.port(),None)),..Default::default()}).await.err().unwrap();
        assert!(error.to_string().contains("blocked"));
        proxy.await.unwrap();
        assert!(request.await.unwrap()[0].contains("provider.test"));
        assert_eq!(dns_requests.await.unwrap().len(),2);
    }
}

pub fn is_allowed_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            octets[0] != 0 && octets[0] != 127 && !(octets[0] == 169 && octets[1] == 254) && !ip.is_multicast()
        }
        IpAddr::V6(ip) => !ip.is_loopback() && !ip.is_unspecified() && !ip.is_unicast_link_local() && !ip.is_multicast()
            && ip.to_ipv4().map(|ip| is_allowed_address(IpAddr::V4(ip))).unwrap_or(true),
    }
}
