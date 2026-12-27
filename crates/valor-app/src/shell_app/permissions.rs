use super::*;
use std::process::Command;

#[derive(Default)]
pub(super) struct Runtime {
    login: Option<bool>,
    next_drive_check: Option<std::time::Instant>,
    reconnected: Option<Receiver<PathBuf>>,
    next_check: Option<std::time::Instant>,
    pending: Option<Receiver<String>>,
    pub(super) hide_at_login: bool,
}

const LOGIN_UNAVAILABLE: &str = "Login item unavailable.";

#[cfg(target_os = "macos")]
fn login(request: Option<bool>) -> Result<(bool, &'static str), &'static str> {
    extern "C" {
        fn valor_login_item(request: i32) -> i32;
    }
    // Called from the main eframe thread. The bridge returns SMAppServiceStatus.
    match unsafe { valor_login_item(request.map_or(-1, i32::from)) } {
        0 => Ok((false, "Off")),
        1 => Ok((true, "Registered with macOS")),
        2 => Ok((true, "Approval needed in Login Items")),
        -2 => Err("Login Items requires macOS 13 or later."),
        _ => Err(LOGIN_UNAVAILABLE),
    }
}

#[cfg(windows)]
fn system(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join("System32")
            .join(name),
    );
    cmd.creation_flags(0x08000000);
    cmd
}

#[cfg(windows)]
fn login(request: Option<bool>) -> Result<(bool, &'static str), &'static str> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let exe = std::env::current_exe().map_err(|_| "Cannot locate Valor")?;
    let value = format!("\"{}\" --login", exe.display());
    if let Some(enable) = request {
        if enable && value.encode_utf16().count() > 260 {
            return Err("Install Valor in a shorter path to enable startup.");
        }
        let mut cmd = system("reg.exe");
        cmd.args([
            if enable { "add" } else { "delete" },
            key,
            "/v",
            "Valor",
            "/f",
        ]);
        if enable {
            cmd.args(["/t", "REG_SZ", "/d", &value]);
        }
        if !cmd.output().is_ok_and(|o| o.status.success()) {
            return Err("Windows could not update startup. Check Startup Apps.");
        }
    }
    let result = system("reg.exe")
        .args(["query", key, "/v", "Valor"])
        .output()
        .map_err(|_| "Cannot read Windows startup settings")?;
    if !result.status.success() {
        return Ok((false, "Off"));
    }
    Ok((true, "Registered · Check Startup Apps for OS approval"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn login(_: Option<bool>) -> Result<(bool, &'static str), &'static str> {
    Err("Automatic startup is unavailable on this platform.")
}

#[cfg(windows)]
fn firewall(enable: bool) -> String {
    use base64::Engine;
    let Ok(exe) = std::env::current_exe() else {
        return "Cannot locate Valor".into();
    };
    let path = exe.to_string_lossy().replace('\'', "''");
    let mut script = format!(
        r#"
$ErrorActionPreference='Stop'
$app='{path}'
foreach ($name in 'Valor-Private-TCP','Valor-Private-UDP') {{
    Get-NetFirewallRule -Name $name -ErrorAction SilentlyContinue | Remove-NetFirewallRule
}}
"#
    );
    if enable {
        script.push_str(r#"
$rule=@{Direction='Inbound';Action='Allow';Profile='Private';RemoteAddress='LocalSubnet';Program=$app}
New-NetFirewallRule @rule -Name Valor-Private-TCP -DisplayName 'Valor streaming (private LAN)' -Protocol TCP
New-NetFirewallRule @rule -Name Valor-Private-UDP -DisplayName 'Valor discovery (private LAN)' -Protocol UDP -LocalPort 9473,9474
"#);
    }
    let bytes: Vec<_> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let arg = base64::engine::general_purpose::STANDARD.encode(bytes);
    let wrapper=format!("$ErrorActionPreference='Stop'; $p=Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -Verb RunAs -Wait -PassThru -ArgumentList '-NoProfile -NonInteractive -EncodedCommand {arg}'; exit $p.ExitCode");
    let result = system(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &wrapper])
        .output();
    if result.is_ok_and(|o| o.status.success()) {
        if enable {
            "Private LAN rules installed."
        } else {
            "Valor private LAN rules removed."
        }
    } else {
        "Approval cancelled or rule update failed. Check Windows Firewall."
    }
    .into()
}

impl ValorShellApp {
    pub(super) fn permission_action(&mut self, id: &str, ctx: &egui::Context) {
        if id == "scan" {
            self.scan_lan(ctx, false);
            self.cast.rescan();
            return;
        }
        if id == "refresh" {
            self.permissions.next_check = None;
            return;
        }
        #[cfg(windows)]
        if matches!(id, "allow" | "remove") && self.permissions.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            self.permissions.pending = Some(rx);
            self.state.permission_message = "Waiting for Windows approval…".into();
            let enable = id == "allow";
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(firewall(enable));
                ctx.request_repaint();
            });
            return;
        }
        #[cfg(target_os="macos")]
        let result=Command::new("/usr/bin/open").arg(match id {
            "files"=>"x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
            "startup"=>"x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
            "firewall"=>"x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall",
            _=>"x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork",
        }).spawn();
        #[cfg(windows)]
        let result = system("explorer.exe")
            .arg(match id {
                "files" => "ms-settings:privacy-broadfilesystemaccess",
                "startup" => "ms-settings:startupapps",
                "firewall" => "windowsdefender://network",
                _ => "ms-settings:network-status",
            })
            .spawn();
        #[cfg(not(any(windows, target_os = "macos")))]
        let result = Command::new("xdg-open").arg("settings://privacy").spawn();
        if let Err(e) = result {
            self.state.permission_message = format!("Could not open system settings: {e}");
        }
    }

    fn recover_drives(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        if let Some(rx) = &self.permissions.reconnected {
            match rx.try_recv() {
                Ok(path) => {
                    if self.folders.contains(&path) {
                        self.start_scan(path);
                    }
                    ctx.request_repaint();
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => self.permissions.reconnected = None,
            }
        }
        if self
            .permissions
            .next_drive_check
            .is_some_and(|next| now < next)
        {
            return;
        }
        self.permissions.next_drive_check = Some(now + std::time::Duration::from_secs(15));
        let waiting: Vec<_> = self
            .folders
            .iter()
            .filter(|path| {
                self.state
                    .scan_status
                    .get(*path)
                    .is_some_and(|s| s.starts_with("Scan failed: Folder unavailable."))
            })
            .cloned()
            .collect();
        if waiting.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.permissions.reconnected = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in waiting {
                if path.is_dir() {
                    let _ = tx.send(path);
                    ctx.request_repaint();
                }
            }
        });
    }

    pub(super) fn update_permissions(&mut self, ctx: &egui::Context) {
        self.recover_drives(ctx);
        let rt = &mut self.permissions;
        let state = &mut self.state;
        state.tray_ready = self.tray_icon.is_some();
        if rt.hide_at_login {
            rt.hide_at_login = false;
            if state.tray_ready {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        if let Some(rx) = &rt.pending {
            if let Ok(message) = rx.try_recv() {
                state.permission_message = message;
                rt.pending = None;
            }
        }
        let settings_visible = state.in_settings();
        let prefs = &mut state.settings.valor_share;
        let change = rt
            .login
            .filter(|old| *old != prefs.start_at_sign_in)
            .map(|_| prefs.start_at_sign_in);
        let now = std::time::Instant::now();
        if change.is_none()
            && rt
                .next_check
                .is_some_and(|next| now < next || !settings_visible)
        {
            return;
        }
        rt.next_check = Some(now + std::time::Duration::from_secs(8));
        let before = prefs.start_at_sign_in;
        match login(change) {
            Ok((enabled, label)) => {
                prefs.start_at_sign_in = enabled;
                state.login_status = label.into();
            }
            Err(msg) => {
                prefs.start_at_sign_in = rt.login.unwrap_or(false);
                // Keep the system shortcut available when registration cannot be queried.
                state.login_status = if msg == LOGIN_UNAVAILABLE {
                    String::new()
                } else {
                    msg.into()
                };
                if change.is_some() {
                    state.status_toast = Some((msg.into(), now));
                }
            }
        }
        rt.login = Some(prefs.start_at_sign_in);
        if change.is_some() || before != prefs.start_at_sign_in {
            state.persist_settings();
        }
    }
}
