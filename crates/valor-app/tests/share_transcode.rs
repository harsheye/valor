use std::{fs, process::Command};
use valor_cast::{plan_cast_route, probe_media, transcode::*, AvailableEncoders, CastProtocol};
use valor_core::settings::CastPreferences;

#[test]
fn nested_cache_respects_active_streams() {
    let root = tempfile::tempdir().unwrap();
    let live = root.path().join("live/a0/b120/v720");
    let old = root.path().join("old/a0/b0/v720");
    for dir in [&live, &old] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("seg.m4s"), [0u8; 1024]).unwrap();
    }
    prune_inactive_segments(root.path(), 1024, std::slice::from_ref(&live));
    assert!(live.exists());
    assert!(!old.exists());
}

#[test]
#[ignore = "4K 10-bit media and local encoder check"]
fn hdr_4k_to_sdr() {
    let ffmpeg = valor_cast::find_binary("ffmpeg").unwrap();
    let probe_bin = valor_cast::find_binary("ffprobe").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("hdr.mkv");
    let setup = Command::new(&ffmpeg).args(["-v","error","-f","lavfi","-i",
        "testsrc2=size=3840x2160:rate=24,format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc","-t","2.5","-c:v","libx265",
        "-preset","ultrafast","-x265-params","pools=4:log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc","-color_primaries","bt2020",
        "-color_trc","smpte2084","-colorspace","bt2020nc"]).arg(&source).output().unwrap();
    assert!(
        setup.status.success(),
        "{}",
        String::from_utf8_lossy(&setup.stderr)
    );
    let probe = probe_media(&source, 0.0, &[]);
    assert!(probe.video.as_ref().unwrap().is_hdr);
    let caps = probe_available_encoders();
    for (encoder, enabled) in [("software", true), ("nvenc", caps.nvenc), ("qsv", caps.qsv)] {
        if !enabled {
            continue;
        }
        let prefs = CastPreferences {
            preferred_encoder: encoder.into(),
            max_height: 720,
            force_sdr: true,
            ..Default::default()
        };
        let plan = plan_cast_route(&probe, CastProtocol::WebReceiver, 0, None, &prefs, &caps);
        assert!(plan.force_sdr);
        assert_eq!(
            plan.ffmpeg_encoder,
            match encoder {
                "software" => "libx264",
                "nvenc" => "h264_nvenc",
                "qsv" => "h264_qsv",
                _ => unreachable!(),
            }
        );
        let dir = temp.path().join(encoder);
        fs::create_dir(&dir).unwrap();
        let args = build_ffmpeg_hls_args_with_cache(
            &source,
            &dir,
            0.0,
            &plan,
            &HlsCacheOptions::default(),
        );
        let start = std::time::Instant::now();
        let out = Command::new(&ffmpeg).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        eprintln!("Testing 4K HDR -> SDR {encoder} in {:?}", start.elapsed());
        let check = Command::new(&probe_bin)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=height,pix_fmt,color_transfer,color_primaries",
                "-of",
                "default=nw=1",
            ])
            .arg(dir.join("master.m3u8"))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&check.stdout);
        for key in [
            "height=720",
            "pix_fmt=yuv420p\n",
            "color_transfer=bt709",
            "color_primaries=bt709",
        ] {
            assert!(text.replace('\r', "").contains(key), "{encoder}: {text}");
        }
    }
}

#[test]
fn real_ffmpeg_single_and_multi_variant_hls() {
    check_hls(
        "software",
        720,
        &AvailableEncoders {
            x264: true,
            ..Default::default()
        },
    );
    check_hls(
        "software",
        480,
        &AvailableEncoders {
            x264: true,
            ..Default::default()
        },
    );
}

#[test]
#[ignore = "requires a local hardware encoder with multiple sessions"]
fn hardware_single_and_multi_variant_hls() {
    let avail = probe_available_encoders();
    if !avail.qsv && !avail.nvenc {
        eprintln!("Skipping GPU check, no Quick Sync or NVENC adapter available");
        return;
    }
    // Exercise Quick Sync while the optional CUDA resize probe warms up.
    for (encoder, supported) in [("qsv", avail.qsv), ("nvenc", avail.nvenc)] {
        if supported {
            check_hls(encoder, 720, &avail);
        }
    }
}

fn check_hls(encoder: &str, height: u32, avail: &AvailableEncoders) {
    let (Some(ffmpeg), Some(_)) = (
        valor_cast::find_binary("ffmpeg"),
        valor_cast::find_binary("ffprobe"),
    ) else {
        eprintln!("Skipping real media test, FFmpeg tools unavailable");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("test clip.mp4");
    let setup = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            if height == 480 {
                "testsrc2=size=960x540:rate=24"
            } else {
                "testsrc2=size=1600x900:rate=24"
            },
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "4.5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ])
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        setup.status.success(),
        "{}",
        String::from_utf8_lossy(&setup.stderr)
    );
    let probe = probe_media(&input, 0.0, &[]);
    let prefs = CastPreferences {
        max_height: height,
        preferred_encoder: encoder.to_owned(),
        ..Default::default()
    };
    let plan = plan_cast_route(&probe, CastProtocol::WebReceiver, 0, None, &prefs, avail);
    for abr in [false, true] {
        let dir = temp.path().join(if abr { "adaptive" } else { "single" });
        fs::create_dir(&dir).unwrap();
        let opts = HlsCacheOptions {
            keep_segments: true,
            abr_ladder: abr,
            fmp4: abr,
            ..Default::default()
        };
        let args = build_ffmpeg_hls_args_with_cache(&input, &dir, 0.0, &plan, &opts);
        eprintln!(
            "Testing {} with adaptive={abr} cuda_scaling={}",
            plan.ffmpeg_encoder,
            args.iter().any(|s| s.contains("scale_cuda="))
        );
        let out = Command::new(&ffmpeg).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let master = dir.join("master.m3u8");
        let text = fs::read_to_string(&master).unwrap();
        if abr {
            let mut expected = abr_ladder_for(height, encoder == "nvenc" && avail.hevc_nvenc);
            if encoder == "software" {
                expected.retain(|r| r.height == height || r.height == 360);
                assert!(!args.iter().any(|a| a == "-hwaccel" || a.contains("cuda")));
            }
            assert_eq!(
                text.matches("#EXT-X-STREAM-INF").count(),
                expected.len(),
                "{text}"
            );
            for rendition in expected {
                let playlist = dir.join(format!("{}.m3u8", rendition.name));
                let decoded = Command::new(&ffmpeg)
                    .args(["-v", "error", "-xerror", "-i"])
                    .arg(&playlist)
                    .args(["-map", "0:v:0", "-frames:v", "1", "-f", "null", "-"])
                    .output()
                    .unwrap();
                assert!(
                    decoded.status.success(),
                    "{} {}",
                    playlist.display(),
                    String::from_utf8_lossy(&decoded.stderr)
                );
            }
            assert!(text.contains("a0.m3u8"), "{text}");
        }
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|ext| ext == "m3u8") {
                continue;
            }
            let playlist = fs::read_to_string(path).unwrap();
            for line in playlist
                .lines()
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                assert!(dir.join(line).is_file(), "missing {line}");
            }
        }
        let decode = Command::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(master)
            .args([
                "-map", "0:v:0", "-map", "0:a:0", "-t", "0.3", "-f", "null", "-",
            ])
            .output()
            .unwrap();
        assert!(
            decode.status.success(),
            "{}",
            String::from_utf8_lossy(&decode.stderr)
        );
    }
}
