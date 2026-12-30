//! Bounded synthetic buffering run through Valor's actual localhost ZIP proxy.
//! Read a signed URL from stdin and isolate the playback cache.
use std::{
    io::Read,
    time::{Duration, Instant},
};
use valor_player::{
    remote_zip::{inspect_source, InspectedSource, Opening, Source},
    PlaybackState, PlayerSnapshot,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("valor-bench-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    // Before any other thread starts.
    unsafe {
        std::env::set_var("LOCALAPPDATA", &dir);
    }
    let result = run();
    std::fs::remove_dir_all(dir)?;
    result
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let start = Instant::now();
    let InspectedSource::List(list) = inspect_source(input.trim().into())? else {
        return Err("expected ZIP".into());
    };
    let Source::Play(stream) = list.select_with_cache(
        0,
        valor_core::settings::NetworkCache {
            disk_mb: 128,
            ..Default::default()
        },
    )?
    else {
        return Err("expected stream".into());
    };
    println!("inspection + opening {:.2}s", start.elapsed().as_secs_f64());
    let snapshot = PlayerSnapshot {
        state: PlaybackState::Buffering,
        remote_starving: true,
        duration_secs: 6200.,
        ..Default::default()
    };
    let url = stream.url.clone();
    let start = Instant::now();
    let mut proc = std::process::Command::new("curl")
        .args([
            "-q",
            "-fs",
            "--noproxy",
            "*",
            "--max-time",
            "90",
            "-r",
            "0-33554431",
            &url,
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    let mut pipe = proc.stdout.take().unwrap();
    let mut data = Vec::new();
    let mut peak = 0;
    let mut buf = [0; 65536];
    let mut first = None;
    std::thread::scope(|scope| -> std::io::Result<()> {
        let read = scope.spawn(|| -> std::io::Result<()> {
            loop {
                let n = pipe.read(&mut buf)?;
                if n == 0 {
                    return Ok(());
                }
                data.extend_from_slice(&buf[..n]);
                if data.len() >= 4 << 20 && first.is_none() {
                    first = Some(start.elapsed());
                }
            }
        });
        while !read.is_finished() {
            stream.update_playback(&url, &snapshot, None, false, false, &Opening::default());
            if let Some((n, _)) = stream.connections(&url) {
                peak = peak.max(n);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        read.join().unwrap()
    })?;
    let elapsed = start.elapsed().as_secs_f64();
    if !proc.wait()?.success() || data.len() != 32 << 20 {
        return Err("incomplete proxy read".into());
    }
    println!(
        "4 MiB ready {:.2}s  32 MiB {:.2}s  {:.2} MB/s  sampled peak {} active",
        first.unwrap().as_secs_f64(),
        elapsed,
        data.len() as f64 / elapsed / 1e6,
        peak
    );
    use std::io::Write;
    let mut hash = std::process::Command::new("shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    hash.stdin.take().unwrap().write_all(&data)?;
    hash.wait()?;
    Ok(())
}
