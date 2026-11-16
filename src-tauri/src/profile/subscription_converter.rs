use super::subscription_metadata::decode_base64;
use anyhow::{bail, Result};
use reqwest::Url;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

fn decode(value: &str) -> String {
    urlencoding::decode(value).map(|value| value.into_owned()).unwrap_or_else(|_| value.into())
}
fn string<'a>(value: &'a Value, name: &str) -> &'a str { value[name].as_str().unwrap_or("") }
fn number(value: &Value, fallback: u64) -> u64 {
    value.as_u64().or_else(|| value.as_str().and_then(|value| value.parse().ok())).unwrap_or(fallback)
}
fn transport(node: &mut Value, network: &str, path: &str, host: &str, service: &str) {
    node["network"] = json!(network);
    match network {
        "ws" => {
            node["ws-opts"] = json!({"path": path});
            if !host.is_empty() { node["ws-opts"]["headers"] = json!({"Host": host}); }
        }
        "grpc" => node["grpc-opts"] = json!({"grpc-service-name": service}),
        "h2" => {
            node["h2-opts"] = json!({"path": path});
            if !host.is_empty() { node["h2-opts"]["host"] = json!(host.split(',').map(str::trim).collect::<Vec<_>>()); }
        }
        "http" => {
            node["http-opts"] = json!({"path": [path]});
            if !host.is_empty() { node["http-opts"]["headers"] = json!({"Host": [host]}); }
        }
        _ => {}
    }
}

pub fn parse_proxy_uri(raw: &str) -> Option<Value> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') { return None; }
    let (scheme, body) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme == "vmess" {
        let source: Value = serde_json::from_str(&decode_base64(body)?).ok()?;
        let server = string(&source, "add");
        let server = if server.is_empty() { string(&source, "address") } else { server };
        let server = server.trim_matches(['[', ']']);
        let port = number(&source["port"], 0);
        let uuid = string(&source, "id");
        if server.is_empty() || !(1..=65535).contains(&port) || uuid.is_empty() { return None; }
        let name = decode(string(&source, "ps"));
        let cipher = source["scy"].as_str().or_else(|| source["cipher"].as_str()).unwrap_or("auto");
        let mut node = json!({"name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
            "type":"vmess", "server":server, "port":port, "uuid":uuid, "cipher":cipher,
            "alterId":number(&source["aid"], 0), "udp":true,
            "tls": source["tls"] == "tls" || source["tls"] == "1" || source["tls"] == true});
        let sni = source["sni"].as_str().or_else(|| source["host"].as_str());
        if let Some(sni) = sni { node["servername"] = json!(sni); }
        if let Some(fp) = source["fp"].as_str() { node["client-fingerprint"] = json!(fp); }
        if source["alpn"].is_array() { node["alpn"] = source["alpn"].clone(); }
        else if let Some(alpn) = source["alpn"].as_str() { node["alpn"] = json!(alpn.split(',').collect::<Vec<_>>()); }
        let network = source["net"].as_str().unwrap_or("tcp").to_ascii_lowercase();
        let path = source["path"].as_str().unwrap_or("/");
        transport(&mut node, &network, path, string(&source,"host"), source["path"].as_str().or_else(|| source["serviceName"].as_str()).unwrap_or(""));
        return Some(node);
    }
    if scheme == "ss" {
        let (body, name) = body.split_once('#').unwrap_or((body, ""));
        let (main, query) = body.split_once('?').unwrap_or((body, ""));
        let encoded_main = !main.contains('@');
        let expanded;
        let main = if main.contains('@') { main } else { expanded = decode_base64(main)?; &expanded };
        let (credentials, endpoint) = main.rsplit_once('@')?;
        let encoded_credentials = !credentials.contains(':');
        let decoded;
        let credentials = if credentials.contains(':') { credentials } else { decoded = decode_base64(credentials)?; &decoded };
        let (cipher, password) = credentials.split_once(':')?;
        if cipher.is_empty() || password.is_empty() { return None; }
        let endpoint = endpoint.trim_end_matches('/');
        let port = endpoint.rsplit_once(':')?.1.parse::<u16>().ok()?;
        let endpoint = Url::parse(&format!("http://{}", endpoint)).ok()?;
        if port == 0 { return None; }
        let server = endpoint.host_str()?.trim_matches(['[', ']']);
        let name = decode(name);
        let mut node = json!({"name":if name.trim().is_empty(){format!("{}:{}", server, port)}else{name.trim().into()},
            "type":"ss", "server":server, "port":port, "cipher":if encoded_main || encoded_credentials {cipher.into()}else{decode(cipher)}, "password":if encoded_main || encoded_credentials {password.into()}else{decode(password)}, "udp":true});
        let query = Url::parse(&format!("http://unused/?{}", query)).ok()?;
        if let Some(plugin) = query.query_pairs().find_map(|(key,value)| (key == "plugin").then(|| value.into_owned())) {
            let mut parts = plugin.split(';');
            let plugin = parts.next()?;
            let plugin = if ["obfs-local","simple-obfs"].contains(&plugin) { "obfs" } else { plugin };
            let mut options = Map::new();
            for part in parts {
                let (key,value) = part.split_once('=').map(|(k,v)|(k,json!(v))).unwrap_or((part,json!(true)));
                let key = if plugin == "obfs" && key == "obfs" { "mode" } else if plugin == "obfs" && key == "obfs-host" { "host" } else { key };
                if !key.trim().is_empty() { options.insert(key.trim().into(),value); }
            }
            if plugin == "v2ray-plugin" { options.entry("mode").or_insert(json!("websocket")); }
            node["plugin"] = json!(plugin);
            if !options.is_empty() { node["plugin-opts"] = Value::Object(options); }
        }
        return Some(node);
    }
    if !["vless","trojan","hysteria2","hy2","hysteria","wireguard","snell","tuic","socks5","socks","http","https"].contains(&scheme.as_str()) { return None; }
    let url = Url::parse(raw).ok()?;
    let server = url.host_str()?.trim_matches(['[', ']']);
    let default_port = match scheme.as_str() { "trojan"|"hysteria2"|"hy2"|"hysteria"|"tuic"|"https"=>443,"wireguard"=>51820,"http"=>80,"socks"|"socks5"=>1080,_=>0 };
    let port = url.port().unwrap_or(default_port);
    if port == 0 || server.is_empty() { return None; }
    let params: HashMap<String,String> = url.query_pairs().map(|(key,value)|(key.into_owned(),value.into_owned())).collect();
    let p = |key:&str| params.get(key).map(String::as_str).unwrap_or("");
    let user = decode(url.username());
    let name = decode(url.fragment().unwrap_or(""));
    let kind = match scheme.as_str() { "hy2"=>"hysteria2", "socks"=>"socks5", "https"=>"http", _=>&scheme };
    let fallback = match kind { "hysteria"=>format!("Hysteria-{}:{}",server,port), "wireguard"=>format!("WireGuard-{}:{}",server,port), "snell"=>format!("Snell-{}:{}",server,port), _=>format!("{}:{}",server,port) };
    let mut node = json!({"name":if name.trim().is_empty(){fallback}else{name.trim().into()},"type":kind,"server":server,"port":port,"udp":true});
    match kind {
        "vless"|"tuic" => { if user.is_empty(){return None;} node["uuid"]=json!(user); }
        "trojan"|"hysteria2" => {
            if user.is_empty(){return None;}
            node["password"] = json!(if kind=="hysteria2" { url.password().map(|password| format!("{}:{}",user,decode(password))).unwrap_or(user) } else { user });
        }
        "snell" => { if user.is_empty(){return None;} node["psk"]=json!(user); node["version"]=json!(p("version").parse::<u32>().unwrap_or(1)); }
        "wireguard" => {
            let public = ["publickey","public-key","pk"].iter().map(|key|p(key)).find(|value|!value.is_empty())?;
            let ip = ["ip","address"].iter().map(|key|p(key)).find(|value|!value.is_empty())?;
            if user.is_empty(){return None;}
            node["private-key"]=json!(user); node["public-key"]=json!(public); node["ip"]=json!(ip);
            if let Some(psk)=["pre-shared-key","presharedkey","preshared-key","psk"].iter().map(|key|p(key)).find(|value|!value.is_empty()){node["pre-shared-key"]=json!(psk);}
            if let Ok(mtu)=p("mtu").parse::<u32>(){node["mtu"]=json!(mtu);}
            if !p("reserved").is_empty(){let values=p("reserved").split(',').map(str::parse::<u8>).collect::<std::result::Result<Vec<_>,_>>().ok()?;node["reserved"]=json!(values);}
        }
        "http"|"socks5" => {
            node.as_object_mut()?.remove("udp");
            if !user.is_empty(){node["username"]=json!(user);}
            if let Some(password)=url.password(){node["password"]=json!(decode(password));}
            if scheme=="https"{node["tls"]=json!(true);}
        }
        "hysteria" => {
            let auth=if !p("auth").is_empty(){p("auth")}else{&user};
            if !auth.is_empty(){node["auth-str"]=json!(auth);}
            node["protocol"]=json!(if p("protocol").is_empty(){"udp"}else{p("protocol")});
            for (key,alias) in [("up","upmbps"),("down","downmbps")] { let value=if p(key).is_empty(){p(alias)}else{p(key)}; if !value.is_empty(){node[key]=json!(value);} }
        }
        _ => {}
    }
    let sni=if !p("sni").is_empty(){p("sni")}else if kind=="vless"{p("host")}else{p("peer")};
    if !sni.is_empty(){node[if kind=="vless"{"servername"}else{"sni"}]=json!(sni);}
    for (param,key) in [("flow","flow"),("fp","client-fingerprint"),("obfs","obfs"),("obfs-password","obfs-password"),("congestion_control","congestion-controller")] {
        if !p(param).is_empty(){node[key]=json!(p(param));}
    }
    if p("insecure")=="1" || p("allowInsecure")=="1" {node["skip-cert-verify"]=json!(true);}
    if !p("alpn").is_empty(){node["alpn"]=json!(p("alpn").split(',').map(str::trim).collect::<Vec<_>>());}
    if kind=="vless" && ["tls","reality"].contains(&p("security")) {
        node["tls"]=json!(true);
        if p("security")=="reality" && !p("pbk").is_empty(){node["reality-opts"]=json!({"public-key":p("pbk")});if !p("sid").is_empty(){node["reality-opts"]["short-id"]=json!(p("sid"));}}
    }
    if kind=="tuic" {node["ip-version"]=json!("prefer-ipv4");if let Some(password)=url.password(){node["password"]=json!(decode(password));}}
    if ["vless","trojan"].contains(&kind){
        let network=if p("type").is_empty(){"tcp"}else{p("type")};
        let path=if p("path").is_empty(){"/"}else{p("path")};
        let service=if p("serviceName").is_empty(){p("path")}else{p("serviceName")};
        transport(&mut node,network,path,p("host"),service);
        let packet=if p("packetEncoding").is_empty(){p("packet-encoding")}else{p("packetEncoding")};
        if !packet.is_empty(){node["packet-encoding"]=json!(packet);}
    }
    if kind=="snell" && !p("obfs").is_empty(){node.as_object_mut()?.remove("obfs");node["obfs-opts"]=json!({"mode":p("obfs")});if !p("obfs-host").is_empty(){node["obfs-opts"]["host"]=json!(p("obfs-host"));}}
    Some(node)
}

fn clash_yaml(content: &str) -> bool {
    let Ok(Value::Object(parsed)) = serde_yaml::from_str::<Value>(content) else { return false; };
    ["proxies","proxy-providers","proxy-groups","rules","rule-providers"].iter().any(|key|parsed.contains_key(*key))
}
fn reserve(base: &str, occupied: &mut HashSet<String>) -> String {
    let mut name = base.to_string();
    for suffix in 1.. {
        if occupied.insert(name.clone()) { return name; }
        name = format!("{} ({})",base,suffix);
    }
    unreachable!()
}

pub fn convert_subscription(content: &str) -> Result<String> {
    if clash_yaml(content) { return Ok(content.into()); }
    let decoded = decode_base64(content);
    if let Some(decoded)=&decoded { if clash_yaml(decoded){return Ok(decoded.clone());} }
    let candidate = decoded.as_deref().unwrap_or(content);
    let mut nodes: Vec<Value> = candidate.lines().filter_map(parse_proxy_uri).collect();
    if nodes.is_empty(){bail!("Subscription contains no supported Clash configuration or proxy URIs");}
    let names: Vec<String> = nodes.iter().map(|node|string(node,"name").trim().into()).collect();
    let builtins=["DIRECT","REJECT","REJECT-DROP","PASS","COMPATIBLE","GLOBAL"];
    let mut occupied: HashSet<String> = names.iter().cloned().chain(builtins.iter().map(|name|name.to_string())).collect();
    let mut seen: HashSet<String> = builtins.iter().map(|name|name.to_string()).collect();
    for (node,name) in nodes.iter_mut().zip(names){node["name"]=json!(if seen.insert(name.clone()){name}else{reserve(&name,&mut occupied)});}
    let names: Vec<Value> = nodes.iter().map(|node|node["name"].clone()).collect();
    let mut groups: HashSet<String> = names.iter().filter_map(|name|name.as_str().map(str::to_string)).collect();
    let select=reserve("PROXY",&mut groups);let auto=reserve("AUTO",&mut groups);
    let mut options=vec![json!(auto)];options.extend(names.clone());
    Ok(serde_yaml::to_string(&json!({"proxies":nodes,"proxy-groups":[
        {"name":select,"type":"select","proxies":options},
        {"name":auto,"type":"url-test","url":"https://www.gstatic.com/generate_204","interval":300,"tolerance":50,"proxies":names}],
        "rules":[format!("MATCH,{}",select)]}))?)
}
