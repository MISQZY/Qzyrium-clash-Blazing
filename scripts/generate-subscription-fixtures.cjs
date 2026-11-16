const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')
const yaml = require('yaml')
const root = process.cwd()
const reference = path.resolve(process.env.QZYRIUM_ELECTRON_SOURCE || '../QzyriumVPN', 'src/shared/subscription-converter.ts')
const code = ts.transpileModule(fs.readFileSync(reference, 'utf8'), { compilerOptions: { module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,esModuleInterop:true } }).outputText
const exportsObject = {}
vm.runInThisContext(`(function(exports,require){${code}\n})`)(exportsObject, require)
const {parseProxyUri,convertSubscriptionToClashYaml} = exportsObject
const b64 = text => Buffer.from(text).toString('base64')
const id = 'b831381d-6324-4d53-ad4f-8cda48b30811'
const uris = [
  'ss://'+b64('aes-256-gcm:password')+'@example.com:8388/#SS',
  'ss://'+b64('aes-256-gcm:literal%2Fpassword')+'@example.com:8388/#Percent',
  'ss://'+b64('chacha20-ietf-poly1305:secret@example.com:9000')+'#Legacy',
  ...['obfs-local;obfs=http;obfs-host=example.com','v2ray-plugin;tls;path=/ws?key=value==&encoded=%2F'].map(plugin=>'ss://'+b64('aes-256-gcm:password')+'@[2001:db8::1]:8388/?plugin='+encodeURIComponent(plugin)+'#Plugin'),
  ...['ws','grpc','h2','http'].map(net=>'vmess://'+b64(JSON.stringify({ps:'VMess',add:'example.com',port:'443',id,aid:'0',net,path:'/ws',host:'example.com',tls:'tls',fp:'chrome',alpn:'h2,http/1.1'}))),
  `vless://${id}@example.com:443?security=reality&pbk=key&sid=1234&sni=example.com&flow=xtls-rprx-vision&fp=chrome#Reality`,
  `vless://${id}@example.com:443?security=tls&type=ws&path=%2Fws&host=example.com&packetEncoding=xudp#VlessWS`,
  `vless://${id}@example.com:443?security=tls&type=grpc&serviceName=service#VlessGRPC`,
  'trojan://secret@example.com:443?sni=example.com&alpn=h2,http/1.1&type=ws&path=/tr#Trojan',
  'hy2://user:pass@example.com:443?sni=example.com&insecure=1&obfs=salamander&obfs-password=obfs#Hy2',
  `tuic://${id}:secret@example.com:443?congestion_control=bbr&alpn=h3#Tuic`,
  'hysteria://secret@example.com:443?up=100&down=200&peer=example.com&insecure=1',
  'wireguard://private@example.com:51820?publickey=public&ip=192.0.2.1&mtu=1400&reserved=1,2,3',
  'snell://secret@example.com:443?version=3&obfs=tls&obfs-host=example.com',
  'socks5://user:secret@example.com:1080#Socks',
  'http://user:secret@example.com:8080#HTTP',
  'ss://bad', 'vless://@example.com:443', 'unknown://x@example.com:1234'
]
const configInputs = [uris.slice(0,20).join('\n'), ...[['Node','Node','Node (1)','Node (2)','Node'],['DIRECT','DIRECT','DIRECT (1)','AUTO','PROXY']].map(names=>names.map(name=>'trojan://secret@example.com:443#'+encodeURIComponent(name)).join('\n'))]
const document = { provenance:'QzyriumVPN/src/shared/subscription-converter.ts', proxies:uris.map(uri=>({uri,expected:parseProxyUri(uri)})), configs:configInputs.flatMap(source=>[source,b64(source)]).map(source=>({source,expected:yaml.parse(convertSubscriptionToClashYaml(source))})) }
fs.mkdirSync(path.join(root,'src-tauri/tests/fixtures'),{recursive:true})
fs.writeFileSync(path.join(root,'src-tauri/tests/fixtures/subscription-converter.json'),JSON.stringify(document,null,2)+'\n')
console.log(`Generated ${document.proxies.length} URI and ${document.configs.length} configuration fixtures from Electron`)
