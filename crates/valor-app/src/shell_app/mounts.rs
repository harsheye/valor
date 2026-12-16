//! Manage read-only rclone mounts. Credentials and host keys stay in rclone.
use super::{ScanUiEvent, ValorShellApp};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub(super) const PREFIX: &str = "rclone:";
const REQUIREMENTS: &str =
    "Install rclone with mount support and configure an SFTP, FTP, SMB or WebDAV profile.";

fn command() -> Command {
    #[cfg(target_os = "macos")]
    let program = ["/usr/local/bin/rclone", "/opt/homebrew/bin/rclone"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .unwrap_or("rclone");
    #[cfg(not(target_os = "macos"))]
    let program = "rclone";
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    cmd
}

fn parse(source: &str) -> Result<(&str, &str), String> {
    let (name, path) = source
        .split_once(':')
        .ok_or("Use a configured profile and path, for example HomeNAS:Movies")?;
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_- ".contains(c))
        || path.starts_with("//")
        || path.contains([':', '\\'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| p == "..")
    {
        return Err(
            "Enter a profile name and folder, without a URL, password or parent path.".into(),
        );
    }
    Ok((name, path))
}

fn target(source: &str) -> Result<PathBuf, String> {
    let (name, path) = parse(source)?;
    let dir =
        directories::ProjectDirs::from("com", "valor", "Valor").ok_or("No app data folder")?;
    let key = ring::digest::digest(&ring::digest::SHA256, source.as_bytes());
    let label = path
        .split('/')
        .rev()
        .find(|s| !s.is_empty())
        .unwrap_or(name);
    let label: String = label
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .take(60)
        .collect();
    Ok(dir
        .data_dir()
        .join("mounts")
        .join(hex::encode(key))
        .join(format!("{name} - {label}")))
}

fn mounted(root: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((root.metadata(),root.parent().and_then(|p|p.metadata().ok())),(Ok(a),Some(b)) if a.dev()!=b.dev())
    }
    #[cfg(not(unix))]
    {
        root.is_dir()
    }
}

pub(super) struct Mount(Child, #[cfg(target_os = "macos")] Option<PathBuf>);
impl Drop for Mount {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(root) = &self.1 {
            let _ = Command::new("/sbin/umount").arg(root).status();
        }
        if matches!(self.0.try_wait(), Ok(None)) {
            #[cfg(unix)]
            {
                let _ = Command::new("/bin/kill")
                    .arg("-TERM")
                    .arg(self.0.id().to_string())
                    .status();
            }
            #[cfg(unix)]
            for _ in 0..10 {
                if matches!(self.0.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn start(source: &str, root: &Path) -> Result<Mount, String> {
    let (name, _) = parse(source)?;
    if root != target(source)? {
        return Err("Unexpected network mount path".into());
    }
    let profiles = command()
        .args(["listremotes", "--long", "--ask-password=false"])
        .output()
        .map_err(|_| REQUIREMENTS)?;
    let profiles = String::from_utf8_lossy(&profiles.stdout);
    let kind = profiles.lines().find_map(|line| {
        line.trim_start()
            .strip_prefix(name)?
            .strip_prefix(':')?
            .split_whitespace()
            .next()
    });
    if !matches!(kind, Some("sftp" | "ftp" | "smb" | "webdav")) {
        return Err(format!("Profile unavailable. {REQUIREMENTS}"));
    }
    std::fs::create_dir_all(root.parent().unwrap()).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    if root.is_symlink() || mounted(root) || root.read_dir().is_ok_and(|mut it| it.next().is_some())
    {
        return Err("Mount folder already in use.".into());
    }
    #[cfg(target_os = "macos")]
    if !Path::new("/Library/Filesystems/macfuse.fs").exists() {
        return bridge(source, root);
    }
    let mut mount = Mount(
        command()
            .args([
                "mount",
                "--read-only",
                "--ask-password=false",
                "--dir-cache-time",
                "30s",
                "--",
            ])
            .arg(source)
            .arg(root)
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| REQUIREMENTS)?,
        #[cfg(target_os = "macos")]
        None,
    );
    let now = Instant::now();
    while now.elapsed() < Duration::from_secs(20) {
        if mount.0.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if mounted(root) && root.read_dir().is_ok() {
            return Ok(mount);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("Mount failed. Check the profile, folder access and filesystem driver.".into())
}

#[derive(Default)]
pub(super) struct Mounts {
    active: HashMap<PathBuf, Mount>,
    pending: std::collections::HashSet<PathBuf>,
    next: Option<Instant>,
}

impl ValorShellApp {
    pub(super) fn mount_source(&mut self, source: String, ctx: &eframe::egui::Context) {
        let root = match target(&source) {
            Ok(p) => p,
            Err(e) => {
                self.state.mount_status = e;
                return;
            }
        };
        if self.mounts.active.contains_key(&root) || !self.mounts.pending.insert(root.clone()) {
            self.state.mount_status = "Already connected or connecting.".into();
            return;
        }
        self.state.mount_status = format!("Connecting to {source}…");
        let tx = self.scan_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = start(&source, &root);
            let _ = tx.send(ScanUiEvent::Mounted(root, source, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn accept_mount(
        &mut self,
        root: PathBuf,
        source: String,
        result: Result<Mount, String>,
    ) {
        if !self.mounts.pending.remove(&root) {
            return;
        }
        let mount = match result {
            Ok(m) => m,
            Err(e) => {
                self.state.mount_status = e;
                return;
            }
        };
        if !self.folders.contains(&root) {
            let saved = self
                .db
                .add_shared_folder_tree(&root)
                .and_then(|mut folder| {
                    folder.folder_type = format!("{PREFIX}{source}");
                    self.db.save_folder(&folder)
                });
            if let Err(e) = saved {
                self.state.mount_status = e.to_string();
                return;
            }
            self.folders.push(root.clone());
            self.state.add_folder(root.clone());
            self.state
                .mount_sources
                .insert(root.clone(), source.clone());
        }
        if self.mounts.next.is_none() {
            self.mounts.next = Some(Instant::now() + Duration::from_secs(60));
        }
        self.mounts.active.insert(root.clone(), mount);
        self.state.mount_status = format!("Connected to {source}");
        self.pending_scans.insert(root);
    }

    pub(super) fn update_mounts(&mut self, ctx: &eframe::egui::Context) {
        if self.state.mount_sources.is_empty() {
            return;
        }
        let now = Instant::now();
        if self.mounts.next.is_none() {
            for source in self
                .state
                .mount_sources
                .values()
                .cloned()
                .collect::<Vec<_>>()
            {
                self.mount_source(source, ctx);
            }
        }
        if self.mounts.next.is_none_or(|t| now >= t) {
            self.mounts.next = Some(now + Duration::from_secs(60));
            // FTP and some SFTP backends cannot emit native change events.
            let count = self.mounts.active.len();
            self.mounts.active.retain(|path, mount| {
                if matches!(mount.0.try_wait(), Ok(None)) {
                    self.pending_scans.insert(path.clone());
                    true
                } else {
                    self.state.mount_status =
                        "Network folder disconnected. Select Reconnect to retry.".into();
                    false
                }
            });
            if self.mounts.active.len() < count {
                self.refresh_scanned_items();
            }
        }
        ctx.request_repaint_after(self.mounts.next.unwrap().saturating_duration_since(now));
    }

    pub(super) fn forget_mount(&mut self, path: &Path) {
        self.state.mount_sources.remove(path);
        self.mounts.pending.remove(path);
        self.mounts.active.remove(path);
        self.state.mount_status.clear();
    }
}

#[test]
fn mount_sources_are_profiles_not_urls_or_flags() {
    for bad in [
        ":sftp:server",
        "--config:file",
        "user:pass@host:22",
        "ftp://host",
        "NAS:../other",
        "foo,host=x:path",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert_eq!(
        parse("Home NAS:TV/Season 1").unwrap(),
        ("Home NAS", "TV/Season 1")
    );
    assert!(target("Home NAS:TV/Season 1").unwrap() != target("Home NAS:Shows/Season 1").unwrap());
}

// Apple's WebDAV client provides a driverless, read-only mount on macOS.
#[cfg(target_os = "macos")]
fn bridge(source: &str, root: &Path) -> Result<Mount, String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut random = [0; 32];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "Cannot initialize mount")?;
    let prefix = hex::encode(random);
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map_err(|e| e.to_string())?;
    let mut child = Mount(
        command()
            .args([
                "serve",
                "webdav",
                "--addr",
                &addr.to_string(),
                "--baseurl",
                &prefix,
                "--read-only",
                "--dir-cache-time",
                "5s",
                "--ask-password=false",
                "--",
                source,
            ])
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| REQUIREMENTS)?,
        None,
    );
    for _ in 0..100 {
        if child.0.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if std::net::TcpStream::connect(addr).is_ok() {
            let ok = Command::new("/sbin/mount_webdav")
                .args(["-s", "-o", "rdonly"])
                .arg(format!("http://{addr}/{prefix}/"))
                .arg(root)
                .status()
                .is_ok_and(|s| s.success());
            if ok {
                child.1 = Some(root.to_owned());
                if mounted(root) && root.read_dir().is_ok() {
                    return Ok(child);
                }
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Cannot mount the read-only network folder. Check your rclone profile.".into())
}
#[test]
#[ignore = "needs VALOR_TEST_PROFILE pointing to a test rclone profile with audio and video"]
fn managed_mount_scan() {
    let source = std::env::var("VALOR_TEST_PROFILE").unwrap();
    let root = target(&source).unwrap();
    let handle = start(&source, &root).unwrap();
    let db = super::Database::in_memory().unwrap();
    let mut count = None;
    for _ in 0..2 {
        let now = Instant::now();
        super::scan_directory(&root, &db, Default::default(), Default::default(), |_| {}).unwrap();
        let items = db.get_all_items().unwrap();
        eprintln!("{} entries in {:?}", items.len(), now.elapsed());
        assert!(items.iter().any(|i| i.file_path.ends_with(".wav")));
        assert!(items.iter().any(|i| i.file_path.ends_with(".mp4")));
        assert_eq!(*count.get_or_insert(items.len()), items.len());
    }
    drop(handle);
    assert!(!mounted(&root));
}
