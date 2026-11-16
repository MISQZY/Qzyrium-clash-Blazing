use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, process::Command, sync::Arc};
use tracing::info;
use super::desktop_command::{CommandRunner, NativeCommands};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum LinuxBackend { #[serde(rename="gnome")] Gnome, #[serde(rename="kde")] Kde }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinuxSnapshotEntry { pub schema: String, pub key: String, pub value: Option<String> }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinuxProxySnapshot { pub version: u32, pub backend: LinuxBackend, pub binary: String, pub values: Vec<LinuxSnapshotEntry> }

pub fn gnome_entries() -> Vec<(&'static str, &'static str)> { vec![
    ("org.gnome.system.proxy.http","host"),("org.gnome.system.proxy.http","port"),
    ("org.gnome.system.proxy.https","host"),("org.gnome.system.proxy.https","port"),
    ("org.gnome.system.proxy.socks","host"),("org.gnome.system.proxy.socks","port"),
    ("org.gnome.system.proxy","ignore-hosts"),("org.gnome.system.proxy","autoconfig-url"),("org.gnome.system.proxy","mode") ] }
pub fn kde_entries() -> Vec<&'static str> { vec!["httpProxy","httpsProxy","socksProxy","NoProxyFor","Proxy Config Script","ProxyType"] }
pub fn to_gvariant_string(value: &str) -> String { format!("'{}'",value.replace('\\',"\\\\").replace('\'',"\\'")) }

pub struct LinuxProxySettings { recovery_file: PathBuf, runner: Arc<dyn CommandRunner> }
impl LinuxProxySettings {
    pub fn new(recovery_file: PathBuf) -> Self { Self { recovery_file, runner: Arc::new(NativeCommands) } }
    pub fn is_kde() -> bool { std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase().contains("kde") || std::env::var("KDE_FULL_SESSION").as_deref()==Ok("true") }
    pub fn find_kwriteconfig() -> Option<String> { ["kwriteconfig6","kwriteconfig5"].into_iter().find(|bin| NativeCommands.run(bin,&["--version"]).is_ok()).map(str::to_string) }
    pub fn is_gnome_available() -> bool { NativeCommands.run("gsettings",&["--version"]).is_ok() }
    pub fn read_snapshot(path: &Path) -> Result<Option<LinuxProxySnapshot>> {
        let bytes=match std::fs::read(path) { Ok(bytes)=>bytes, Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(None), Err(error)=>return Err(error.into()) };
        if bytes.len()>1024*1024 { bail!("Linux proxy recovery file is too large"); }
        let snapshot: LinuxProxySnapshot=serde_json::from_slice(&bytes).context("Invalid Linux proxy recovery file")?;
        if snapshot.version!=1 { bail!("Unsupported Linux proxy recovery version"); }
        Ok(Some(snapshot))
    }
    pub fn write_snapshot(path: &Path, snapshot: &LinuxProxySnapshot) -> Result<()> {
        use std::io::Write;
        if let Some(parent)=path.parent() { std::fs::create_dir_all(parent)?; }
        let temp=path.with_extension(format!("tmp.{}",uuid::Uuid::new_v4()));
        let result=(||->Result<()> { let mut file=std::fs::File::create(&temp)?; file.write_all(&serde_json::to_vec_pretty(snapshot)?)?; file.sync_all()?; drop(file); std::fs::rename(&temp,path)?; Ok(()) })();
        if result.is_err() { let _=std::fs::remove_file(temp); }
        result
    }
    fn validate(snapshot: &LinuxProxySnapshot) -> Result<()> {
        let expected: Vec<(String,String)>=match snapshot.backend { LinuxBackend::Gnome=>gnome_entries().into_iter().map(|(s,k)|(s.into(),k.into())).collect(), LinuxBackend::Kde=>kde_entries().into_iter().map(|k|("Proxy Settings".into(),k.into())).collect() };
        let binary_ok=match snapshot.backend { LinuxBackend::Gnome=>snapshot.binary=="gsettings", LinuxBackend::Kde=>["kwriteconfig5","kwriteconfig6"].contains(&snapshot.binary.as_str()) };
        let actual: std::collections::HashSet<_>=snapshot.values.iter().map(|entry|(entry.schema.clone(),entry.key.clone())).collect();
        if !binary_ok || actual.len()!=snapshot.values.len() || actual.len()!=expected.len() || expected.iter().any(|key|!actual.contains(key)) { bail!("Incomplete or invalid Linux proxy snapshot; retained for recovery"); }
        Ok(())
    }
    pub fn capture(&self) -> Result<LinuxProxySnapshot> {
        if let Some(existing)=Self::read_snapshot(&self.recovery_file)? { Self::validate(&existing)?; return Ok(existing); }
        let kde=["kwriteconfig6","kwriteconfig5"].into_iter().find(|bin|Self::is_kde() && self.runner.run(bin,&["--version"]).is_ok());
        let (backend,binary)=if let Some(binary)=kde { (LinuxBackend::Kde,binary.to_string()) } else if self.runner.run("gsettings",&["--version"]).is_ok() { (LinuxBackend::Gnome,"gsettings".into()) } else {
            let binary=["kwriteconfig6","kwriteconfig5"].into_iter().find(|bin|self.runner.run(bin,&["--version"]).is_ok()).context("No supported Linux proxy backend")?;
            (LinuxBackend::Kde,binary.into())
        };
        let keys=match backend { LinuxBackend::Gnome=>gnome_entries().into_iter().map(|(s,k)|(s.to_string(),k.to_string())).collect::<Vec<_>>(), LinuxBackend::Kde=>kde_entries().into_iter().map(|k|("Proxy Settings".into(),k.into())).collect() };
        let sentinel=format!("qzyrium-absent-{}",uuid::Uuid::new_v4());
        let mut values=Vec::new();
        for (schema,key) in keys {
            let value=match backend {
                LinuxBackend::Gnome=>Some(self.runner.run(&binary,&["get",&schema,&key])?),
                LinuxBackend::Kde=> { let value=self.runner.run(&binary.replace("kwriteconfig","kreadconfig"),&["--file","kioslaverc","--group",&schema,"--key",&key,"--default",&sentinel])?; (value!=sentinel).then_some(value) }
            };
            values.push(LinuxSnapshotEntry{schema,key,value});
        }
        let snapshot=LinuxProxySnapshot{version:1,backend,binary,values};
        Self::write_snapshot(&self.recovery_file,&snapshot)?;
        Ok(snapshot)
    }
    fn write(&self,snapshot:&LinuxProxySnapshot,schema:&str,key:&str,value:Option<&str>)->Result<()> {
        match (&snapshot.backend,value) {
            (LinuxBackend::Gnome,Some(value))=>self.runner.run(&snapshot.binary,&["set",schema,key,value]),
            (LinuxBackend::Gnome,None)=>self.runner.run(&snapshot.binary,&["reset",schema,key]),
            (LinuxBackend::Kde,Some(value))=>self.runner.run(&snapshot.binary,&["--file","kioslaverc","--group",schema,"--key",key,value]),
            (LinuxBackend::Kde,None)=>self.runner.run(&snapshot.binary,&["--file","kioslaverc","--group",schema,"--key",key,"--delete"]),
        }?; Ok(())
    }
    fn mode<'a>(&self,snapshot:&'a LinuxProxySnapshot)->(&'static str,&'static str) { match snapshot.backend { LinuxBackend::Gnome=>("org.gnome.system.proxy","mode"), LinuxBackend::Kde=>("Proxy Settings","ProxyType") } }
    fn deactivate(&self,snapshot:&LinuxProxySnapshot)->Result<()> { let (schema,key)=self.mode(snapshot); self.write(snapshot,schema,key,Some(if snapshot.backend==LinuxBackend::Gnome {"'none'"}else{"0"})) }
    fn notify(&self,snapshot:&LinuxProxySnapshot)->Result<()> {
        if snapshot.backend==LinuxBackend::Gnome { return Ok(()); }
        let mut success=false;
        for args in [vec!["--type=signal","--dest=org.kde.kded5","/kded","org.kde.kded5.reloadConfiguration"],vec!["--type=signal","--dest=org.kde.kded6","/kded","org.kde.kded6.reloadConfiguration"],vec!["--type=signal","/KIO/Scheduler","org.kde.KIO.Scheduler.reparseSlaveConfiguration","string:"]] { success|=self.runner.run("dbus-send",&args).is_ok(); }
        if !success { bail!("Cannot notify KDE of proxy configuration changes"); } Ok(())
    }
    pub fn restore(&self)->Result<()> {
        let Some(snapshot)=Self::read_snapshot(&self.recovery_file)? else {return Ok(())}; Self::validate(&snapshot)?;
        self.deactivate(&snapshot)?;
        let (schema,key)=self.mode(&snapshot);
        let mut errors=Vec::new();
        for entry in snapshot.values.iter().filter(|entry|entry.schema!=schema || entry.key!=key) { if let Err(error)=self.write(&snapshot,&entry.schema,&entry.key,entry.value.as_deref()) { errors.push(error.to_string()); } }
        if !errors.is_empty() { bail!("Proxy recovery incomplete: {}; snapshot retained",errors.join("; ")); }
        let activation=snapshot.values.iter().find(|entry|entry.schema==schema && entry.key==key).context("Missing proxy activation snapshot")?;
        self.write(&snapshot,schema,key,activation.value.as_deref())?;
        self.notify(&snapshot)?;
        std::fs::remove_file(&self.recovery_file)?; Ok(())
    }
    fn apply(&self,edit:impl FnOnce(&LinuxProxySnapshot)->Result<()>)->Result<()> {
        let snapshot=self.capture()?;
        let result=(|| {self.deactivate(&snapshot)?; edit(&snapshot)?; self.notify(&snapshot)})();
        if let Err(error)=result { return match self.restore() {Ok(())=>Err(error),Err(restore)=>Err(anyhow::anyhow!("{error}; rollback failed: {restore}"))}; } Ok(())
    }
    pub fn set_manual(&self,host:&str,port:u16,bypass:&[String])->Result<()> {
        self.apply(|snapshot| {
            match snapshot.backend {
                LinuxBackend::Gnome=> {
                    for schema in ["org.gnome.system.proxy.http","org.gnome.system.proxy.https","org.gnome.system.proxy.socks"] {
                        self.write(snapshot,schema,"host",Some(&to_gvariant_string(host)))?;
                        self.write(snapshot,schema,"port",Some(&port.to_string()))?;
                    }
                    self.write(snapshot,"org.gnome.system.proxy","ignore-hosts",Some(&format!("[{}]",bypass.iter().map(|value|to_gvariant_string(value)).collect::<Vec<_>>().join(", "))))?;
                    self.write(snapshot,"org.gnome.system.proxy","mode",Some("'manual'"))?;
                },
                LinuxBackend::Kde=> {
                    let address=if host.contains(':')&&!host.starts_with('['){format!("[{host}]")}else{host.into()};
                    for (key,value) in [("httpProxy",format!("http://{address}:{port}")),("httpsProxy",format!("http://{address}:{port}")),("socksProxy",format!("socks://{address}:{port}")),("NoProxyFor",bypass.join(","))] { self.write(snapshot,"Proxy Settings",key,Some(&value))?; }
                    self.write(snapshot,"Proxy Settings","ProxyType",Some("1"))?;
                }
            }; Ok(())
        })
    }
    pub fn set_auto(&self,url:&str)->Result<()> { self.apply(|snapshot| { match snapshot.backend {
        LinuxBackend::Gnome=>{self.write(snapshot,"org.gnome.system.proxy","autoconfig-url",Some(&to_gvariant_string(url)))?;self.write(snapshot,"org.gnome.system.proxy","mode",Some("'auto'"))?;},
        LinuxBackend::Kde=>{self.write(snapshot,"Proxy Settings","Proxy Config Script",Some(url))?;self.write(snapshot,"Proxy Settings","ProxyType",Some("2"))?;}
    }; Ok(()) }) }
    pub fn get_status(&self)->Result<bool> { let Some(snapshot)=Self::read_snapshot(&self.recovery_file)? else {return Ok(false)};Self::validate(&snapshot)?;
        let value=match snapshot.backend {LinuxBackend::Gnome=>self.runner.run(&snapshot.binary,&["get","org.gnome.system.proxy","mode"])?,LinuxBackend::Kde=>self.runner.run(&snapshot.binary.replace("kwriteconfig","kreadconfig"),&["--file","kioslaverc","--group","Proxy Settings","--key","ProxyType"])?};
        Ok(matches!(value.trim().trim_matches('\''),"manual"|"auto"|"1"|"2"))
    }
    pub fn disable(&self)->Result<()> {self.restore()}
}

pub fn flush_system_dns() {
    #[cfg(windows)]
    {
        let _ = Command::new("ipconfig").arg("/flushdns").output();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("resolvectl").arg("flush-caches").output();
    }
}

pub fn grant_linux_core_capabilities(binary: &Path) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    let setcap_candidates = [
        "/usr/sbin/setcap",
        "/sbin/setcap",
        "/usr/bin/setcap",
        "/bin/setcap",
    ];

    let setcap_bin = setcap_candidates
        .iter()
        .find(|p| Path::new(p).exists())
        .copied();

    let Some(setcap) = setcap_bin else {
        bail!("Cannot install Mihomo network capabilities: install libcap2-bin (Debian/Ubuntu) or libcap (RPM).");
    };

    let bin_str = binary.to_string_lossy();
    let args = ["cap_net_admin,cap_net_bind_service+ep", &bin_str];

    let is_root = false; // By default invoke pkexec for unprivileged user
    let res = if is_root {
        Command::new(setcap).args(args).status()
    } else {
        Command::new("/usr/bin/pkexec")
            .arg(setcap)
            .args(args)
            .status()
    };

    match res {
        Ok(s) if s.success() => {
            info!("Successfully granted Linux core network capabilities");
            Ok(())
        }
        _ => {
            bail!("Cannot install Mihomo network capabilities. Authorize the setcap request through polkit and ensure filesystem supports file capabilities.");
        }
    }
}

pub fn apply_linux_startup(enabled: bool) -> Result<()> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let autostart_dir = Path::new(&home).join(".config").join("autostart");
    let desktop_file = autostart_dir.join("qzyrium-clash.desktop");

    if !enabled {
        if desktop_file.exists() {
            let _ = std::fs::remove_file(&desktop_file);
            info!("Removed Linux autostart desktop entry");
        }
        return Ok(());
    }

    std::fs::create_dir_all(&autostart_dir)?;
    let exec_path = std::env::var("APPIMAGE")
        .or_else(|_| std::env::current_exe().map(|p| p.to_string_lossy().to_string()))
        .unwrap_or_else(|_| "qzyrium-clash".into());

    let entry = format!(
r#"[Desktop Entry]
Type=Application
Version=1.0
Name=Qzyrium Clash
Comment=Qzyrium Clash VPN Client
Exec="{exec_path}" --silent
Icon=qzyrium-clash
Terminal=false
Categories=Network;
StartupWMClass=Qzyrium-clash
X-GNOME-Autostart-enabled=true
"#
    );

    std::fs::write(&desktop_file, entry)?;
    info!("Configured Linux autostart: {:?}", desktop_file);
    Ok(())
}

#[cfg(test)]
mod transaction_tests {
    use super::*;
    use std::sync::Mutex;
    #[derive(Default)]
    struct Fake { values: Mutex<std::collections::HashMap<(String,String),String>>, fail_read: Mutex<bool>, fail_key: Mutex<Option<String>>, writes: Mutex<Vec<(String,String)>> }
    impl Fake { fn original()->Arc<Self> { let fake=Arc::new(Self::default()); for (schema,key) in gnome_entries() {fake.values.lock().unwrap().insert((schema.into(),key.into()),if key=="mode" {"'none'".into()}else{"original".into()});} fake } }
    impl CommandRunner for Fake {
        fn run(&self,program:&str,args:&[&str])->Result<String> {
            if program!="gsettings" {bail!("unexpected backend");}
            if args==["--version"] {return Ok("1".into());}
            let key=(args[1].to_string(),args[2].to_string());
            if args[0]=="get" {if *self.fail_read.lock().unwrap(){bail!("cannot capture");}return Ok(self.values.lock().unwrap()[&key].clone());}
            self.writes.lock().unwrap().push((key.1.clone(),args.get(3).unwrap_or(&"").to_string()));
            if self.fail_key.lock().unwrap().as_deref()==Some(args[2]) {bail!("simulated command failure");}
            self.values.lock().unwrap().insert(key,args.get(3).unwrap_or(&"").to_string());Ok(String::new())
        }
    }
    #[test]
    fn failed_capture_never_mutates_or_creates_a_recovery_file() {
        let dir=tempfile::tempdir().unwrap();let fake=Fake::original();*fake.fail_read.lock().unwrap()=true;
        let service=LinuxProxySettings{recovery_file:dir.path().join("recovery.json"),runner:fake.clone()};
        assert!(service.set_manual("127.0.0.1",8123,&[]).is_err());
        assert!(fake.writes.lock().unwrap().is_empty());assert!(!service.recovery_file.exists());
    }
    #[test]
    fn failed_restore_keeps_snapshot_and_retries_before_restoring_activation() {
        let dir=tempfile::tempdir().unwrap();let fake=Fake::original();let original=fake.values.lock().unwrap().clone();
        let service=LinuxProxySettings{recovery_file:dir.path().join("recovery.json"),runner:fake.clone()};
        service.set_manual("127.0.0.1",8123,&[]).unwrap();
        *fake.fail_key.lock().unwrap()=Some("host".into());
        assert!(service.restore().is_err());assert!(service.recovery_file.exists());
        assert_eq!(fake.values.lock().unwrap()[&("org.gnome.system.proxy".into(),"mode".into())],"'none'");
        *fake.fail_key.lock().unwrap()=None;service.restore().unwrap();
        assert!(!service.recovery_file.exists());assert_eq!(*fake.values.lock().unwrap(),original);
        assert_eq!(fake.writes.lock().unwrap().last().unwrap(),&("mode".into(),"'none'".into()));
    }
    #[test]
    fn failed_apply_reports_failure_and_preserves_recovery_when_rollback_also_fails() {
        let dir=tempfile::tempdir().unwrap();let fake=Fake::original();*fake.fail_key.lock().unwrap()=Some("port".into());
        let service=LinuxProxySettings{recovery_file:dir.path().join("recovery.json"),runner:fake.clone()};
        assert!(service.set_auto("http://127.0.0.1/pac").is_ok());
        assert!(service.set_manual("127.0.0.1",8123,&[]).is_err());assert!(service.recovery_file.exists());
        *fake.fail_key.lock().unwrap()=None;service.restore().unwrap();assert!(!service.recovery_file.exists());
    }
    #[test]
    fn snapshot_failure_happens_before_first_desktop_mutation() {
        let dir=tempfile::tempdir().unwrap();let fake=Fake::original();let path=dir.path().join("blocked");std::fs::create_dir(&path).unwrap();
        let service=LinuxProxySettings{recovery_file:path,runner:fake.clone()};
        assert!(service.set_manual("127.0.0.1",8123,&[]).is_err());assert!(fake.writes.lock().unwrap().is_empty());
    }
}
