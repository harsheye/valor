use serde_json::{json, Value};
use std::{
    io::{Error, Result},
    path::PathBuf,
    process::Stdio,
    sync::mpsc::Sender,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, Command},
    sync::watch,
};
use valor_core::{compute_fingerprint, network_history};

pub(super) struct Job {
    pub plugin: PathBuf,
    pub source: PathBuf,
    pub audio: usize,
    pub lang: String,
    pub duration: u64,
    pub lead: u64,
}
#[derive(Copy, Clone)]
pub(super) struct Clock {
    pub session: u64,
    pub position: u64,
}
fn process(path: PathBuf) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    cmd
}
fn ffmpeg() -> PathBuf {
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe() {
        for path in [
            exe.with_file_name(&name),
            exe.with_file_name("tools").join(&name),
        ] {
            if path.is_file() {
                return path;
            }
        }
    }
    name.into()
}
async fn decode(job: &Job, start: u64, end: u64) -> Result<Vec<u8>> {
    if end <= start || end - start > 15000 || end > job.duration {
        return Err(Error::other("Invalid audio request"));
    }
    let size = (end - start) as usize * 64;
    let mut cmd = process(ffmpeg());
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "1",
        "-ss",
        &format!("{:.3}", start as f64 / 1000.),
    ]);
    if job.source.is_absolute() {
        cmd.args(["-protocol_whitelist", "file,pipe"]);
    } else {
        cmd.args([
            "-rw_timeout",
            "8000000",
            "-protocol_whitelist",
            "http,https,tcp,tls,crypto,pipe",
        ]);
    }
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        cmd.arg("-i")
            .arg(&job.source)
            .args([
                "-t",
                &format!("{:.3}", (end - start) as f64 / 1000.),
                "-map",
                &format!("0:a:{}", job.audio),
                "-vn",
                "-sn",
                "-af",
                "aresample=16000:async=1:first_pts=0",
                "-ac",
                "1",
                "-f",
                "f32le",
                "pipe:1",
            ])
            .output(),
    )
    .await??;
    let mut pcm = output.stdout;
    if !output.status.success()
        || pcm.is_empty()
        || (pcm.len() + 32000 < size && end != job.duration)
    {
        return Err(Error::other("Could not decode the selected audio range"));
    }
    pcm.resize(size, 0);
    Ok(pcm)
}
async fn write(stdin: &mut ChildStdin, msg: Value) -> Result<()> {
    stdin.write_all(format!("{msg}\n").as_bytes()).await
}
impl Job {
    pub async fn run(
        self,
        mut clock: watch::Receiver<Clock>,
        tx: Sender<Value>,
        mut export: tokio::sync::mpsc::Receiver<String>,
    ) -> Result<()> {
        let media_id = if self.source.is_absolute() {
            compute_fingerprint(&self.source).map_err(Error::other)?
        } else {
            network_history::playback_key(self.source.as_os_str().as_encoded_bytes())
        };
        let mut child = process(self.plugin.clone())
            .args(["serve", "--stdio"])
            .stdin(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut now = *clock.borrow_and_update();
        write(&mut stdin,json!({"command":"start","media_id":media_id,"audio_track":self.audio,"language":self.lang,"duration_ms":self.duration,"position_ms":now.position,"session":now.session,"lookahead_ms":self.lead})).await?;
        loop {
            tokio::select! {
                biased;
                change=clock.changed()=>{
                    if change.is_err(){break}
                    let next=*clock.borrow_and_update();
                    let command=if next.session==now.session{"tick"}else{"seek"};
                    now=next;
                    write(&mut stdin,json!({"command":command,"session":now.session,"position_ms":now.position})).await?;
                }
                Some(format)=export.recv()=>{
                    write(&mut stdin,json!({"command":"export","session":now.session,"format":format})).await?;
                }
                line=lines.next_line()=>{
                    let line=line?.ok_or_else(||Error::other("Subtitle plugin exited"))?;
                    let event:Value=serde_json::from_str(&line)?;
                    if event["event"]=="error"{return Err(Error::other(event["message"].as_str().unwrap_or("Subtitle plugin error").to_owned()))}
                    if event["session"]!=now.session && !matches!(event["event"].as_str(),Some("export"|"detected"|"ready")){continue}
                    if event["event"]=="need_pcm"{
                        let start=event["start_ms"].as_u64().ok_or_else(||Error::other("Missing start"))?;
                        let end=event["end_ms"].as_u64().ok_or_else(||Error::other("Missing end"))?;
                        let mut interrupt=clock.clone();
                        let pcm=tokio::select!{
                            _=interrupt.wait_for(|t|t.session!=now.session)=>continue,
                            data=decode(&self,start,end)=>data?
                        };
                        for (i,packet) in pcm.chunks(32000).enumerate(){
                            if clock.borrow().session!=now.session{break}
                            write(&mut stdin,json!({"command":"pcm","session":now.session,"position_ms":start+i as u64*500,"bytes":packet.len()})).await?;
                            stdin.write_all(packet).await?;
                        }
                    }else if tx.send(event).is_err(){break}
                }
            }
        }
        child.kill().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires VALOR_ASR_PLUGIN and a 90+ second spoken VALOR_ASR_VIDEO"]
    fn video_seek() {
        assert!(
            std::env::var_os("VALOR_ASR_CACHE_DIR").is_some(),
            "Run with an empty temporary cache directory"
        );
        let first = play(false);
        assert_eq!(first, play(true));
    }
    fn play(reload: bool) -> String {
        let job = Job {
            plugin: std::env::var_os("VALOR_ASR_PLUGIN").unwrap().into(),
            source: std::env::var_os("VALOR_ASR_VIDEO").unwrap().into(),
            audio: 0,
            lang: "en".into(),
            duration: 90000,
            lead: 30000,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let (control, clock) = watch::channel(Clock {
            session: 1,
            position: 0,
        });
        let (send, export) = tokio::sync::mpsc::channel(1);
        let worker = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(job.run(clock, tx, export))
                .unwrap()
        });
        for (session, position) in [(1, 0), (2, 60000), (3, 0)] {
            if session != 1 {
                control.send(Clock { session, position }).unwrap()
            }
            let mut count = 0;
            loop {
                let event = rx.recv_timeout(Duration::from_secs(30)).unwrap();
                assert_eq!(event["session"], session);
                if event["event"] == "segment" {
                    assert_eq!(event["cached"], reload || session == 3);
                    count += event["cues"].as_array().unwrap().len();
                }
                if event["state"] == "idle" {
                    assert_eq!(event["through_ms"], position + 30000);
                    break;
                }
            }
            assert!(count > 0);
        }
        send.blocking_send("srt".into()).unwrap();
        let e = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(e["event"], "export");
        assert!(e["count"].as_u64().unwrap() > 0);
        drop(control);
        worker.join().unwrap();
        e["text"].as_str().unwrap().into()
    }
}

pub(super) fn eligible_audio<'a>(
    tracks: impl Iterator<Item = (&'a str, bool, bool)>,
) -> Option<usize> {
    let mut ordinal = 0;
    let mut selected = None;
    for (kind, active, external) in tracks {
        if kind == "sub" {
            return None;
        }
        if kind == "audio" && !external {
            if active {
                selected = Some(ordinal)
            }
            ordinal += 1;
        }
    }
    selected
}

#[test]
fn only_offer_without_subtitles() {
    let audio = [("audio", false, false), ("audio", true, false)];
    assert_eq!(eligible_audio(audio.into_iter()), Some(1));
    for external in [false, true] {
        assert_eq!(
            eligible_audio(audio.into_iter().chain([("sub", false, external)])),
            None
        );
    }
    assert_eq!(eligible_audio([("audio", true, true)].into_iter()), None);
}
