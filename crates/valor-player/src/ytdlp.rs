//! HTTP range worker. Drop cancels the process, including while waiting for headers.
use std::{io, process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) async fn download<E>(
    url: &str, validator: &str, start: u64, end: u64, size: u64,
    mut write: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<Result<(), E>, io::Error> {
    if !url.starts_with("https://") && !url.starts_with("http://")
        || url.contains(['\n','\r']) || validator.contains(['\n','\r']) || end >= size || start > end {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let python = ["/opt/homebrew/opt/yt-dlp/libexec/bin/python", "/usr/local/opt/yt-dlp/libexec/bin/python"]
        .into_iter().find(|p| std::path::Path::new(p).is_file())
        .unwrap_or(if cfg!(windows) {"python.exe"} else {"python3"});
    let mut cmd = tokio::process::Command::new(python);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd.args(["-I","-c",include_str!("ytdlp.py")])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .kill_on_drop(true).spawn()?;
    let timeout = Duration::from_secs(15);
    let input = format!("{url}\n{validator}\n{start} {end} {size}");
    tokio::time::timeout(timeout,child.stdin.take().unwrap().write_all(input.as_bytes())).await??;
    let mut stream = child.stdout.take().unwrap();
    let mut left = end-start+1;
    let mut buf = vec![0;65536];
    loop {
        let n = tokio::time::timeout(timeout,stream.read(&mut buf)).await??;
        if n == 0 {break;}
        left = left.checked_sub(n as u64).ok_or(io::ErrorKind::InvalidData)?;
        if let Err(e) = write(&buf[..n]) {return Ok(Err(e));}
    }
    let status = tokio::time::timeout(timeout,child.wait()).await??;
    if !status.success() || left != 0 {
        return Err(io::Error::other(format!("worker {status}, missing {left} bytes")));
    }
    Ok(Ok(()))
}
