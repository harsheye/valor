use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use tracing::{info, warn};

pub fn get_user_identifier() -> String {
    #[cfg(windows)]
    {
        std::env::var("USERNAME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map(|u| format!("{:x}", md5_hash(u.as_bytes())))
            .unwrap_or_else(|_| "default_user".to_string())
    }
    #[cfg(not(windows))]
    {
        std::env::var("USER")
            .map(|u| format!("{:x}", md5_hash(u.as_bytes())))
            .unwrap_or_else(|_| "default_user".to_string())
    }
}

fn md5_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn get_ipc_pipe_name() -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\valor-ipc-{}", get_user_identifier())
    }
    #[cfg(not(windows))]
    {
        if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            let p = Path::new(&runtime_dir).join("valor.sock");
            p.to_string_lossy().to_string()
        } else {
            let dir = PathBuf::from(format!("/tmp/valor-{}", get_user_identifier()));
            let _ = std::fs::create_dir_all(&dir);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            }
            dir.join("valor.sock").to_string_lossy().to_string()
        }
    }
}

pub fn validate_and_canonicalize_path<P: AsRef<Path>>(raw_path: P) -> Result<PathBuf, String> {
    let p = raw_path.as_ref();
    let s = p.to_string_lossy();
    if s.trim().is_empty() {
        return Err("Path is empty".to_string());
    }

    if !p.exists() {
        return Err(format!("Path does not exist: {:?}", p));
    }

    let canonical = match std::fs::canonicalize(p) {
        Ok(c) => c,
        Err(e) => return Err(format!("Canonicalization failed for {:?}: {}", p, e)),
    };

    if !canonical.is_file() && !canonical.is_dir() {
        return Err(format!(
            "Path is neither a regular file nor directory: {:?}",
            canonical
        ));
    }

    Ok(valor_core::path_utils::normalize_path(&canonical))
}

fn decode_file_uri_arg(arg: &str) -> String {
    #[cfg(unix)]
    if let Some(rest) = arg.strip_prefix("file:///") {
        if rest.as_bytes().get(1) != Some(&b':') {
            return url::Url::parse(arg).ok().and_then(|url| url.to_file_path().ok())
                .map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    let raw = if let Some(rest) = arg.strip_prefix("file:///") {
        rest
    } else if let Some(rest) = arg.strip_prefix("file://") {
        rest
    } else {
        return arg.to_string();
    };
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn extract_launch_paths(args: &[String]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].trim();
        if matches!(arg, "--width" | "--height" | "--scale") {
            i += 2;
            continue;
        }
        if arg.starts_with("--") {
            i += 1;
            continue;
        }
        let cleaned = decode_file_uri_arg(arg);
        if let Ok(canon) = validate_and_canonicalize_path(&cleaned) {
            if !paths.contains(&canon) {
                paths.push(canon);
            }
        }
        i += 1;
    }
    paths
}

pub fn validate_ipc_payload_size(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > 65536 {
        Err(format!(
            "Payload exceeds 64KB security limit (got {} bytes)",
            bytes.len()
        ))
    } else {
        Ok(())
    }
}

pub const IPC_ACTIVATE: &str = "__valor_activate__";

pub fn encode_ipc_payload(valid_paths: &[String]) -> String {
    if valid_paths.is_empty() {
        format!("{}\n", serde_json::to_string(IPC_ACTIVATE).unwrap_or_default())
    } else {
        let json = serde_json::to_string(valid_paths).unwrap_or_else(|_| "[]".to_string());
        format!("{json}\n")
    }
}

pub fn decode_ipc_payload(text: &str) -> Option<Vec<String>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(s) = serde_json::from_str::<String>(trimmed) {
        return if s == IPC_ACTIVATE {
            Some(Vec::new())
        } else if s.is_empty() {
            None
        } else {
            Some(vec![s])
        };
    }
    serde_json::from_str::<Vec<String>>(trimmed).ok()
}

pub fn should_forward_to_existing(args: &[String]) -> bool {
    !args.iter().any(|a| a == "--bench")
}

pub fn try_forward_to_existing_instance(args: &[String]) -> Result<bool, String> {
    if !should_forward_to_existing(args) {
        return Ok(false);
    }

    let valid_paths: Vec<String> = extract_launch_paths(args)
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let payload_bytes = encode_ipc_payload(&valid_paths);
    validate_ipc_payload_size(payload_bytes.as_bytes())?;

    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::{
            CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
        };
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
        };

        let pipe_name = get_ipc_pipe_name();
        let wide: Vec<u16> = OsStr::new(&pipe_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let handle = CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                windows::Win32::Storage::FileSystem::FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            );

            if let Ok(h) = handle {
                if h != INVALID_HANDLE_VALUE {
                    use windows::Win32::Storage::FileSystem::WriteFile;
                    let mut bytes_written = 0u32;
                    let write_res = WriteFile(
                        h,
                        Some(payload_bytes.as_bytes()),
                        Some(&mut bytes_written),
                        None,
                    );
                    let _ = CloseHandle(h);

                    if write_res.is_ok() && bytes_written > 0 {
                        info!(
                            "Forwarded {} paths to existing instance via named pipe",
                            valid_paths.len()
                        );
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    #[cfg(not(windows))]
    {
        use std::io::Write;
        use std::os::unix::net::UnixStream;

        let sock_path = get_ipc_pipe_name();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(meta) = std::fs::metadata(&sock_path) {
                let sock_uid = meta.uid();
                let current_uid = unsafe { libc::getuid() };
                if sock_uid != current_uid {
                    return Err(
                        "Socket owner mismatch; refusing connection for security".to_string()
                    );
                }
            }
        }

        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            if stream.write_all(payload_bytes.as_bytes()).is_ok() && stream.flush().is_ok() {
                info!(
                    "Forwarded {} paths to existing instance via Unix socket",
                    valid_paths.len()
                );
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcMessage {
    Activate,
    Open(Vec<PathBuf>),
    OpenRemote {
        url: String,
        filename: Option<String>,
        tmdb_id: Option<u64>,
        title: Option<String>,
        media_type: Option<String>,
        headers: valor_player::disk_cache::RequestHeaders,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRemoteHandoff {
    pub url: String,
    pub headers: valor_player::disk_cache::RequestHeaders,
    pub filename: Option<String>,
    pub tmdb_id: Option<u64>,
    pub title: Option<String>,
    pub media_type: Option<String>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct RemoteHandoffPayload {
    #[serde(rename = "type")]
    kind: String,
    url: String,
    filename: Option<String>,
    tmdb_id: Option<u64>,
    title: Option<String>,
    media_type: Option<String>,
    #[serde(default)]
    headers: RemoteHandoffHeaders,
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
struct RemoteHandoffHeaders {
    #[serde(default)]
    cookie: Option<String>,
    #[serde(default)]
    referer: Option<String>,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
}

pub fn parse_remote_handoff(
    text: &str,
) -> Result<Option<ParsedRemoteHandoff>, &'static str> {
    let trimmed = text.trim();
    if !trimmed.starts_with('{') {
        return Ok(None);
    }
    let payload: RemoteHandoffPayload = serde_json::from_str(trimmed).map_err(|_| "invalid_json")?;
    if payload.kind != "open_remote" {
        return Err("unsupported_message_type");
    }
    let url = valor_player::disk_cache::validate_handoff_url(&payload.url)?;
    let headers = valor_player::disk_cache::RequestHeaders {
        cookie: payload.headers.cookie,
        referer: payload.headers.referer,
        origin: payload.headers.origin,
        user_agent: payload.headers.user_agent,
    }
    .sanitized()?;
    let filename = payload
        .filename
        .map(|s| s.trim().to_owned())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 1024
                && !s.contains(['/', '\\'])
                && !s.chars().any(char::is_control)
        });
    let title = payload
        .title
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control));
    let media_type = payload
        .media_type
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "movie" | "tv"));
    Ok(Some(ParsedRemoteHandoff {
        url,
        headers,
        filename,
        tmdb_id: payload.tmdb_id.filter(|id| *id > 0),
        title,
        media_type,
    }))
}

pub fn forward_raw_payload(payload_bytes: &[u8]) -> Result<bool, String> {
    validate_ipc_payload_size(payload_bytes)?;

    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::{
            CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
        };
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
        };

        let pipe_name = get_ipc_pipe_name();
        let wide: Vec<u16> = OsStr::new(&pipe_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let handle = CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                windows::Win32::Storage::FileSystem::FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            );

            if let Ok(h) = handle {
                if h != INVALID_HANDLE_VALUE {
                    use windows::Win32::Storage::FileSystem::WriteFile;
                    let mut bytes_written = 0u32;
                    let write_res = WriteFile(
                        h,
                        Some(payload_bytes),
                        Some(&mut bytes_written),
                        None,
                    );
                    let _ = CloseHandle(h);
                    if write_res.is_ok() && bytes_written > 0 {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    #[cfg(not(windows))]
    {
        use std::io::Write;
        use std::os::unix::net::UnixStream;

        let sock_path = get_ipc_pipe_name();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(meta) = std::fs::metadata(&sock_path) {
                let sock_uid = meta.uid();
                let current_uid = unsafe { libc::getuid() };
                if sock_uid != current_uid {
                    return Err(
                        "Socket owner mismatch; refusing connection for security".to_string(),
                    );
                }
            }
        }

        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            if stream.write_all(payload_bytes).is_ok() && stream.flush().is_ok() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn write_native_message(stdout: &mut impl std::io::Write, value: &serde_json::Value) {
    if let Ok(bytes) = serde_json::to_vec(value) {
        if let Ok(len) = u32::try_from(bytes.len()) {
            let _ = stdout.write_all(&len.to_le_bytes());
            let _ = stdout.write_all(&bytes);
            let _ = stdout.flush();
        }
    }
}

pub fn run_native_messaging_host() {
    use std::io::Read;
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    let mut len_buf = [0u8; 4];
    if stdin.read_exact(&mut len_buf).is_err() {
        write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": "empty_message" }),
        );
        return;
    }
    let msg_len = u32::from_le_bytes(len_buf) as usize;
    if msg_len == 0 || msg_len > 65536 {
        write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": "invalid_message_size" }),
        );
        return;
    }
    let mut body = vec![0u8; msg_len];
    if stdin.read_exact(&mut body).is_err() {
        write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": "truncated_message" }),
        );
        return;
    }
    let Ok(text) = std::str::from_utf8(&body) else {
        write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": "invalid_utf8" }),
        );
        return;
    };
    if let Ok(message) = serde_json::from_str::<serde_json::Value>(text) {
        if message["type"] == "search_title" {
            let query = message["query"].as_str().unwrap_or("").trim();
            let reply = if query.is_empty() || query.len() > 1024 {
                serde_json::json!({"error": "Enter a title"})
            } else {
                crate::shell_app::browser_tmdb_search(query, message["episode"].as_bool().unwrap_or(false))
            };
            write_native_message(&mut stdout, &reply);
            return;
        }
    }
    let parsed = match parse_remote_handoff(text) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => {
            write_native_message(
                &mut stdout,
                &serde_json::json!({ "ok": false, "error": "unsupported_message_type" }),
            );
            return;
        }
        Err(code) => {
            write_native_message(
                &mut stdout,
                &serde_json::json!({ "ok": false, "error": code }),
            );
            return;
        }
    };
    let encoded = serde_json::json!({
        "type": "open_remote",
        "url": parsed.url,
        "filename": parsed.filename,
        "tmdb_id": parsed.tmdb_id,
        "title": parsed.title,
        "media_type": parsed.media_type,
        "headers": {
            "cookie": parsed.headers.cookie,
            "referer": parsed.headers.referer,
            "origin": parsed.headers.origin,
            "user_agent": parsed.headers.user_agent,
        }
    });
    let mut line = match serde_json::to_vec(&encoded) {
        Ok(v) => v,
        Err(_) => {
            write_native_message(
                &mut stdout,
                &serde_json::json!({ "ok": false, "error": "encode_failed" }),
            );
            return;
        }
    };
    line.push(b'\n');
    match forward_raw_payload(&line) {
        Ok(true) => write_native_message(&mut stdout, &serde_json::json!({ "ok": true })),
        Ok(false) => write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": "Valor is not running" }),
        ),
        Err(err) => write_native_message(
            &mut stdout,
            &serde_json::json!({ "ok": false, "error": err }),
        ),
    }
}

pub fn dispatch_ipc_payload(text: &str, tx: &Sender<IpcMessage>) {
    match parse_remote_handoff(text) {
        Ok(Some(parsed)) => {
            let names = parsed.headers.header_names();
            let host = url::Url::parse(&parsed.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            info!(host = %host, headers = ?names, "IPC received browser handoff");
            let _ = tx.send(IpcMessage::OpenRemote {
                url: parsed.url,
                headers: parsed.headers,
                filename: parsed.filename,
                tmdb_id: parsed.tmdb_id,
                title: parsed.title,
                media_type: parsed.media_type,
            });
            return;
        }
        Ok(None) => {}
        Err(code) => {
            warn!(reason = code, "IPC rejected remote handoff payload");
            return;
        }
    }
    let Some(raw_paths) = decode_ipc_payload(text) else {
        warn!(bytes = text.len(), "IPC received undecodable payload");
        return;
    };
    if raw_paths.is_empty() {
        let _ = tx.send(IpcMessage::Activate);
        return;
    }
    let mut opened = Vec::new();
    for raw in raw_paths {
        match validate_and_canonicalize_path(&raw) {
            Ok(canon) => {
                opened.push(canon);
            }
            Err(_) => warn!("IPC rejected invalid media path"),
        }
    }
    if opened.is_empty() {
        let _ = tx.send(IpcMessage::Activate);
    } else {
        let _ = tx.send(IpcMessage::Open(opened));
    }
}

#[cfg(target_os = "macos")]
fn install_finder_open(sender: Sender<IpcMessage>) {
    use std::{ffi::{CStr, OsStr, c_char}, os::unix::ffi::OsStrExt, sync::OnceLock};
    static SENDER: OnceLock<Sender<IpcMessage>> = OnceLock::new();
    extern "C" {
        fn valor_install_documents(
            callback: extern "C" fn(*const *const c_char, usize),
            restored: extern "C" fn(),
        );
    }
    extern "C" fn restored() {
        if let Some(tx) = SENDER.get() {
            let _ = tx.send(IpcMessage::Activate);
        }
    }
    extern "C" fn receive(paths: *const *const c_char, count: usize) {
        let paths = unsafe { std::slice::from_raw_parts(paths, count) };
        let files: Vec<_> = paths.iter().filter(|p| !p.is_null()).filter_map(|p| {
            let path = OsStr::from_bytes(unsafe { CStr::from_ptr(*p) }.to_bytes());
            validate_and_canonicalize_path(path).ok().filter(|p| p.is_file())
        }).collect();
        if let Some(tx) = SENDER.get().filter(|_| !files.is_empty()) {
            let _ = tx.send(IpcMessage::Open(files));
        }
    }
    if SENDER.set(sender).is_ok() {
        unsafe { valor_install_documents(receive, restored) };
    }
}

pub fn start_instance_ipc(shared: bool) -> Receiver<IpcMessage> {
    let (tx, rx) = channel();
    #[cfg(target_os = "macos")]
    install_finder_open(tx.clone());
    if !shared { return rx; }

    #[cfg(windows)]
    {
        let pipe_name = get_ipc_pipe_name();
        let _ = std::thread::Builder::new()
            .name("valor-ipc-named-pipe".into())
            .spawn(move || run_windows_named_pipe_server(&pipe_name, tx));
    }

    #[cfg(not(windows))]
    {
        let sock_path = get_ipc_pipe_name();
        let _ = std::thread::Builder::new()
            .name("valor-ipc-unix-socket".into())
            .spawn(move || run_unix_socket_server(&sock_path, tx));
    }

    rx
}

pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    _private: (),
}

impl SingleInstanceGuard {
    pub fn try_acquire() -> std::result::Result<Option<Self>, String> {
        #[cfg(windows)]
        {
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::CreateMutexW;

            let name = format!(r"Local\ValorSingleInstance-{}", get_user_identifier());
            let wide: Vec<u16> = OsStr::new(&name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            match unsafe { CreateMutexW(None, false, windows::core::PCWSTR(wide.as_ptr())) } {
                Ok(handle) => {
                    let already = unsafe {
                        windows::Win32::Foundation::GetLastError()
                            == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
                    };
                    if already {
                        let _ = unsafe { CloseHandle(handle) };
                        Ok(None)
                    } else {
                        Ok(Some(Self { handle }))
                    }
                }
                Err(e) => Err(format!("CreateMutexW failed: {e}")),
            }
        }
        #[cfg(not(windows))]
        {
            Ok(Some(Self { _private: () }))
        }
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.handle) };
    }
}

#[cfg(windows)]
fn run_windows_named_pipe_server(pipe_name: &str, tx: Sender<IpcMessage>) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{ReadFile, FILE_FLAGS_AND_ATTRIBUTES};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
    };

    let wide: Vec<u16> = OsStr::new(pipe_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    info!(
        "Starting secure single-instance IPC Named Pipe Server at {}",
        pipe_name
    );

    let mut p_sd = PSECURITY_DESCRIPTOR::default();
    let mut sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: windows::Win32::Foundation::BOOL(0),
    };

    let sd_ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows::core::w!("D:(A;;GA;;;OW)"),
            1,
            &mut p_sd,
            None,
        )
        .is_ok()
    };
    if sd_ok && !p_sd.0.is_null() {
        sa.lpSecurityDescriptor = p_sd.0;
    }

    let sa_ptr = if sd_ok && !p_sd.0.is_null() {
        Some(&sa as *const SECURITY_ATTRIBUTES)
    } else {
        None
    };

    let open_mode = FILE_FLAGS_AND_ATTRIBUTES(0x00000003 | 0x00080000);
    let pipe_mode =
        PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;

    loop {
        unsafe {
            let pipe_handle = CreateNamedPipeW(
                windows::core::PCWSTR(wide.as_ptr()),
                open_mode,
                pipe_mode,
                1,
                65536,
                65536,
                0,
                sa_ptr,
            );

            if pipe_handle == INVALID_HANDLE_VALUE {
                warn!("Failed to create named pipe; retrying in 1s");
                std::thread::sleep(std::time::Duration::from_millis(1000));
                continue;
            }
            let h = pipe_handle;

            let connected = ConnectNamedPipe(h, None);
            if connected.is_ok() {
                let mut buffer = [0u8; 65536];
                let mut bytes_read = 0u32;
                if ReadFile(h, Some(&mut buffer), Some(&mut bytes_read), None).is_ok()
                    && bytes_read > 0
                    && (bytes_read as usize) <= 65536
                {
                    if let Ok(text) = std::str::from_utf8(&buffer[..bytes_read as usize]) {
                        dispatch_ipc_payload(text, &tx);
                    }
                }
                let _ = DisconnectNamedPipe(h);
            }
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
fn run_unix_socket_server(sock_path: &str, tx: Sender<IpcMessage>) {
    use std::io::{BufRead, BufReader, Read};
    use std::os::unix::net::UnixListener;

    let _ = std::fs::remove_file(sock_path);
    let listener = match UnixListener::bind(sock_path) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("Failed to bind Unix domain socket at {}: {}", sock_path, e);
            return;
        }
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(sock_path, std::fs::Permissions::from_mode(0o600));
    }

    info!(
        "Starting single-instance Unix Domain Socket Server at {}",
        sock_path
    );
    for stream in listener.incoming().flatten() {
        let mut reader = BufReader::new(stream).take(65536);
        let mut line = String::new();
        if reader.read_line(&mut line).is_ok() {
            dispatch_ipc_payload(&line, &tx);
        }
    }
}

#[cfg(windows)]
const SUPPORTED_MEDIA_EXTENSIONS: &[&str] = &[
    ".mp4", ".mkv", ".avi", ".mov", ".webm", ".flv", ".wmv", ".m4v", ".ts", ".mts", ".m2ts",
    ".mpg", ".mpeg", ".3gp", ".mp3", ".flac", ".wav", ".ogg", ".m4a", ".aac", ".opus",
    ".mp2", ".wave", ".oga", ".alac", ".m4b", ".aiff", ".aif", ".aifc", ".wma", ".mka",
    ".caf", ".ape", ".wv", ".amr", ".ac3", ".eac3", ".dts", ".tta", ".mpc", ".au",
    ".snd", ".dsf", ".dff", ".tak", ".m4r", ".weba", ".spx", ".aax", ".ra", ".w64",
];

pub fn format_open_command(exe_path: &Path) -> String {
    let norm = valor_core::path_utils::normalize_path(exe_path);
    format!("\"{}\" \"%1\"", norm.to_string_lossy())
}

pub fn should_replace_valor_exe_command(existing_cmd: Option<&str>) -> bool {
    let Some(cmd) = existing_cmd else {
        return true;
    };
    let lower = cmd.to_ascii_lowercase();
    if lower.contains("valor-reference") || lower.contains("valor-embed") || lower.contains("start.bat") {
        return true;
    }
    let trimmed = cmd.trim();
    let exe_part = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    if exe_part.is_empty() {
        return true;
    }
    !Path::new(exe_part).is_file()
}

#[cfg(windows)]
pub fn register_windows_file_associations(force_notify: bool) -> Result<bool, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_reg_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
        let wide_sub = to_wide(subkey);
        let wide_val = value_name.map(to_wide);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(wide_sub.as_ptr()),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return None;
            }
            let mut size = 0u32;
            let val_ptr = wide_val
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
            let q1 = RegQueryValueExW(hkey, val_ptr, None, None, None, Some(&mut size));
            if q1.is_err() || !(2..=16384).contains(&size) {
                let _ = RegCloseKey(hkey);
                return None;
            }
            let mut buf = vec![0u16; (size as usize).div_ceil(2)];
            let mut actual_size = size;
            let q2 = RegQueryValueExW(
                hkey,
                val_ptr,
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut actual_size),
            );
            let _ = RegCloseKey(hkey);
            if q2.is_err() {
                return None;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..len]))
        }
    }

    fn write_reg_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<bool, String> {
        if let Some(existing) = read_reg_sz(subkey, value_name) {
            if existing == data {
                return Ok(false);
            }
        }
        let wide_sub = to_wide(subkey);
        let wide_val = value_name.map(to_wide);
        let wide_data = to_wide(data);
        unsafe {
            let mut hkey = HKEY::default();
            let err = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(wide_sub.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            if err.is_err() {
                return Err(format!("Failed to open/create registry key {subkey}"));
            }
            let val_ptr = wide_val
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
            let byte_slice = std::slice::from_raw_parts(
                wide_data.as_ptr() as *const u8,
                wide_data.len() * std::mem::size_of::<u16>(),
            );
            let res = RegSetValueExW(hkey, val_ptr, 0, REG_SZ, Some(byte_slice));
            let _ = RegCloseKey(hkey);
            if res.is_err() {
                return Err(format!("Failed to write registry value under {subkey}"));
            }
        }
        Ok(true)
    }

    let raw_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let exe_path = valor_core::path_utils::normalize_path(&raw_exe);
    let exe_lower = exe_path.to_string_lossy().to_ascii_lowercase();
    if !force_notify && (exe_lower.contains("\\deps\\") || exe_lower.contains("/deps/")) {
        return Ok(false);
    }

    let exe_str = exe_path.to_string_lossy().to_string();
    let cmd_str = format_open_command(&exe_path);
    let icon_str = format!("\"{exe_str}\",0");
    let exe_name = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Valor.exe");

    let mut changed = false;

    let app_key = format!("Software\\Classes\\Applications\\{exe_name}");
    changed |= write_reg_sz(&app_key, Some("FriendlyAppName"), "Valor")?;
    changed |= write_reg_sz(&format!("{app_key}\\DefaultIcon"), None, &icon_str)?;
    changed |= write_reg_sz(
        &format!("{app_key}\\shell\\open"),
        Some("FriendlyAppName"),
        "Play with Valor",
    )?;
    changed |= write_reg_sz(&format!("{app_key}\\shell\\open\\command"), None, &cmd_str)?;
    for ext in SUPPORTED_MEDIA_EXTENSIONS {
        changed |= write_reg_sz(&format!("{app_key}\\SupportedTypes"), Some(ext), "")?;
    }

    if !exe_name.eq_ignore_ascii_case("Valor.exe") {
        let valor_cmd_key = "Software\\Classes\\Applications\\Valor.exe\\shell\\open\\command";
        let existing_valor_cmd = read_reg_sz(valor_cmd_key, None);
        if should_replace_valor_exe_command(existing_valor_cmd.as_deref()) {
            let sibling_valor = exe_path.parent().map(|p| p.join("Valor.exe"));
            let target_exe = sibling_valor
                .filter(|p| p.is_file())
                .unwrap_or_else(|| exe_path.clone());
            let target_cmd = format_open_command(&target_exe);
            let target_icon = format!("\"{}\",0", target_exe.to_string_lossy());
            let v_app = "Software\\Classes\\Applications\\Valor.exe";
            changed |= write_reg_sz(v_app, Some("FriendlyAppName"), "Valor")?;
            changed |= write_reg_sz(&format!("{v_app}\\DefaultIcon"), None, &target_icon)?;
            changed |= write_reg_sz(
                &format!("{v_app}\\shell\\open"),
                Some("FriendlyAppName"),
                "Play with Valor",
            )?;
            changed |= write_reg_sz(valor_cmd_key, None, &target_cmd)?;
            for ext in SUPPORTED_MEDIA_EXTENSIONS {
                changed |= write_reg_sz(&format!("{v_app}\\SupportedTypes"), Some(ext), "")?;
            }
        }
    }

    changed |= write_reg_sz("Software\\Classes\\Valor.Media", None, "Valor Media File")?;
    changed |= write_reg_sz(
        "Software\\Classes\\Valor.Media",
        Some("FriendlyTypeName"),
        "Valor Media File",
    )?;
    changed |= write_reg_sz("Software\\Classes\\Valor.Media\\DefaultIcon", None, &icon_str)?;
    changed |= write_reg_sz(
        "Software\\Classes\\Valor.Media\\shell\\open",
        Some("FriendlyAppName"),
        "Play with Valor",
    )?;
    changed |= write_reg_sz(
        "Software\\Classes\\Valor.Media\\shell\\open\\command",
        None,
        &cmd_str,
    )?;

    changed |= write_reg_sz("Software\\Valor\\Capabilities", Some("ApplicationName"), "Valor")?;
    changed |= write_reg_sz(
        "Software\\Valor\\Capabilities",
        Some("ApplicationDescription"),
        "Native hardware-accelerated Rust media player and library",
    )?;
    for ext in SUPPORTED_MEDIA_EXTENSIONS {
        changed |= write_reg_sz(
            "Software\\Valor\\Capabilities\\FileAssociations",
            Some(ext),
            "Valor.Media",
        )?;
        changed |= write_reg_sz(
            &format!("Software\\Classes\\{ext}\\OpenWithProgids"),
            Some("Valor.Media"),
            "",
        )?;
    }
    changed |= write_reg_sz(
        "Software\\RegisteredApplications",
        Some("Valor"),
        "Software\\Valor\\Capabilities",
    )?;

    if changed || force_notify {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
        info!("Registered native Valor file associations for {}", exe_str);
    }
    Ok(changed)
}

#[cfg(not(windows))]
pub fn register_windows_file_associations(_force_notify: bool) -> Result<bool, String> {
    Ok(false)
}

#[cfg(windows)]
pub fn open_windows_default_apps_settings() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = OsStr::new("ms-settings:defaultapps")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_windows_default_apps_settings() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_file_uri_arg_decodes_spaces_and_symbols() {
        #[cfg(unix)]
        assert_eq!(decode_file_uri_arg("file:///tmp/My%20Movie.mkv"), "/tmp/My Movie.mkv");
        assert_eq!(
            decode_file_uri_arg("file:///C:/Movies/My%20Video%20%5B4K%5D.mkv"),
            "C:/Movies/My Video [4K].mkv"
        );
        assert_eq!(
            decode_file_uri_arg("D:\\Videos\\clip.mp4"),
            "D:\\Videos\\clip.mp4"
        );
    }

    #[test]
    fn vlc_invalid_ipc_unicode_is_rejected() {
        let (tx, rx) = std::sync::mpsc::channel();
        dispatch_ipc_payload(&format!("{}é", "x".repeat(119)), &tx);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn test_should_replace_legacy_valor_reference_command() {
        assert!(should_replace_valor_exe_command(None));
        assert!(should_replace_valor_exe_command(Some(
            "\"C:\\Users\\Admin\\valor\\valor-reference\\Valor.exe\" \"%1\""
        )));
        assert!(should_replace_valor_exe_command(Some(
            "\"C:\\MissingPath\\Valor.exe\" \"%1\""
        )));
    }

    #[test]
    fn test_validate_and_canonicalize_valid_file() {
        let test_file = Path::new("../../tests/fixtures/media/clip_01_multitrack.mkv");
        if test_file.exists() {
            let canon = validate_and_canonicalize_path(test_file);
            assert!(canon.is_ok());
            assert!(canon.unwrap().is_file());
        }
    }

    #[test]
    fn test_validate_and_canonicalize_valid_dir() {
        let test_dir = Path::new("../../tests/fixtures/media");
        if test_dir.exists() {
            let canon = validate_and_canonicalize_path(test_dir);
            assert!(canon.is_ok());
            assert!(canon.unwrap().is_dir());
        }
    }

    #[test]
    fn test_validate_and_canonicalize_rejects_nonexistent() {
        let invalid = Path::new("non_existent_folder_or_clip_123456.mkv");
        let res = validate_and_canonicalize_path(invalid);
        assert!(res.is_err());
    }

    #[test]
    fn test_validate_and_canonicalize_rejects_empty() {
        let res = validate_and_canonicalize_path("");
        assert!(res.is_err());
    }

    #[test]
    fn test_user_identifier_deterministic() {
        let id1 = get_user_identifier();
        let id2 = get_user_identifier();
        assert_eq!(id1, id2);
        assert!(!id1.is_empty());
    }

    #[test]
    fn test_payload_cap_exceeding_64kb_rejected() {
        let small = vec![0u8; 1024];
        assert!(validate_ipc_payload_size(&small).is_ok());

        let massive = vec![0u8; 65537];
        let res = validate_ipc_payload_size(&massive);
        assert!(res.is_err(), "Payload > 64KB must be rejected");
        assert!(res.unwrap_err().contains("exceeds 64KB"));
    }

    #[test]
    fn test_extract_launch_paths_skips_flags_and_normalizes_paths() {
        let dir = std::env::temp_dir();
        let dir_str = dir.to_string_lossy().to_string();
        let args = vec![
            "--width".to_string(),
            "1280".to_string(),
            "--scale".to_string(),
            "1.5".to_string(),
            dir_str,
            "definitely_missing_12345.mkv".to_string(),
        ];
        let extracted = extract_launch_paths(&args);
        assert_eq!(extracted.len(), 1);
        assert!(!extracted[0].to_string_lossy().starts_with(r"\\?\"));
    }

    #[test]
    fn test_bare_relaunch_encodes_activation() {
        let payload = encode_ipc_payload(&[]);
        assert_eq!(decode_ipc_payload(&payload), Some(Vec::new()));
    }

    #[test]
    fn test_file_payload_roundtrips() {
        let paths = vec![r"C:\Movies\clip.mkv".to_string()];
        let payload = encode_ipc_payload(&paths);
        assert_eq!(decode_ipc_payload(&payload), Some(paths));
    }

    #[test]
    fn remote_handoff_payload_validates_url_and_headers() {
        let valid = r#"{"type":"open_remote","url":"https://store-example.gofile.io/download/web/id/file.mkv","headers":{"cookie":"accountToken=abc","referer":"https://gofile.io/","origin":"https://gofile.io","user_agent":"Test/1.0"}}"#;
        let (tx, rx) = channel();
        dispatch_ipc_payload(valid, &tx);
        match rx.try_recv().unwrap() {
            IpcMessage::OpenRemote { url, headers, .. } => {
                assert_eq!(
                    url,
                    "https://store-example.gofile.io/download/web/id/file.mkv"
                );
                assert_eq!(headers.cookie.as_deref(), Some("accountToken=abc"));
                assert_eq!(headers.referer.as_deref(), Some("https://gofile.io/"));
            }
            other => panic!("unexpected message: {other:?}"),
        }

        let bad_scheme = r#"{"type":"open_remote","url":"file:///etc/passwd","headers":{}}"#;
        dispatch_ipc_payload(bad_scheme, &tx);
        assert!(rx.try_recv().is_err());

        let bad_header = r#"{"type":"open_remote","url":"https://example.com/a.mkv","headers":{"cookie":"a=b\r\nX-Evil: 1"}}"#;
        dispatch_ipc_payload(bad_header, &tx);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn remote_handoff_payload_trims_and_validates_metadata() {
        let valid = r#"{"type":"open_remote","url":"https://example.com/dl","filename":"  Show.S01E03.1080p.mkv  ","tmdb_id":1396,"title":"  Breaking Bad  ","media_type":" TV ","headers":{}}"#;
        let (tx, rx) = channel();
        dispatch_ipc_payload(valid, &tx);
        match rx.try_recv().unwrap() {
            IpcMessage::OpenRemote {
                filename,
                tmdb_id,
                title,
                media_type,
                ..
            } => {
                assert_eq!(filename.as_deref(), Some("Show.S01E03.1080p.mkv"));
                assert_eq!(tmdb_id, Some(1396));
                assert_eq!(title.as_deref(), Some("Breaking Bad"));
                assert_eq!(media_type.as_deref(), Some("tv"));
            }
            other => panic!("unexpected message: {other:?}"),
        }

        let bad_meta = r#"{"type":"open_remote","url":"https://example.com/dl","filename":"../evil.mkv","tmdb_id":0,"title":"   ","media_type":"music","headers":{}}"#;
        dispatch_ipc_payload(bad_meta, &tx);
        match rx.try_recv().unwrap() {
            IpcMessage::OpenRemote {
                filename,
                tmdb_id,
                title,
                media_type,
                ..
            } => {
                assert_eq!(filename, None);
                assert_eq!(tmdb_id, None);
                assert_eq!(title, None);
                assert_eq!(media_type, None);
            }
            other => panic!("unexpected message: {other:?}"),
        }
    }

    #[test]
    fn test_should_forward_unless_bench() {
        assert!(should_forward_to_existing(&[]));
        assert!(should_forward_to_existing(&[r"C:\a.mkv".to_string()]));
        assert!(!should_forward_to_existing(&["--bench".to_string()]));
        assert!(!should_forward_to_existing(&[
            "--width".to_string(),
            "--bench".to_string()
        ]));
    }

    #[cfg(windows)]
    #[test]
    fn test_second_mutex_acquire_is_rejected() {
        let first = SingleInstanceGuard::try_acquire()
            .expect("mutex acquire")
            .expect("first acquire must win");
        let second = SingleInstanceGuard::try_acquire().expect("second acquire call");
        assert!(second.is_none(), "second instance must not win the mutex");
        drop(first);
    }
}
