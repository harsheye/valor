
#[cfg(windows)]
pub fn extract_thumbnail_to_file(
    file_path: &std::path::Path,
    output_path: &std::path::Path,
    max_w: u32,
    max_h: u32,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        SHCreateItemFromParsingName, IShellItemImageFactory, SIIGBF_THUMBNAILONLY,
    };

    if !file_path.exists() {
        return Err("Input file does not exist".into());
    }

    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let wide_path: Vec<u16> = file_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let pcwstr = PCWSTR::from_raw(wide_path.as_ptr());

    let factory: IShellItemImageFactory = unsafe {
        SHCreateItemFromParsingName(pcwstr, None).map_err(|e| format!("SHCreateItem failed: {e}"))?
    };

    let size_struct = SIZE {
        cx: max_w as i32,
        cy: max_h as i32,
    };

    let hbitmap = unsafe {
        factory
            .GetImage(size_struct, SIIGBF_THUMBNAILONLY)
            .map_err(|e| format!("GetImage failed: {e}"))?
    };

    let save_res = unsafe {
        let mut bm: BITMAP = std::mem::zeroed();
        let get_obj_res = GetObjectW(
            HGDIOBJ(hbitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        );

        if get_obj_res == 0 {
            let _ = DeleteObject(HGDIOBJ(hbitmap.0));
            return Err("GetObjectW failed".into());
        }

        let width = bm.bmWidth.max(1) as u32;
        let height = bm.bmHeight.abs().max(1) as u32;

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width as i32;
        bmi.bmiHeader.biHeight = -(height as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 24;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        // GDI aligns every 24-bit row to four bytes, including portrait widths.
        let row = width as usize * 3;
        let stride = row.next_multiple_of(4);
        let mut buffer = vec![0u8; stride * height as usize];
        let hdc = GetDC(None);
        let lines = GetDIBits(
            hdc,
            hbitmap,
            0,
            height,
            Some(buffer.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, hdc);
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));

        if lines == 0 {
            return Err("GetDIBits failed".into());
        }

        if row != stride {
            for y in 1..height as usize {
                buffer.copy_within(y * stride..y * stride + row, y * row);
            }
            buffer.truncate(row * height as usize);
        }
        for chunk in buffer.as_chunks_mut::<3>().0 {
            chunk.swap(0, 2);
        }

        if let Some(img) = image::RgbImage::from_raw(width, height, buffer) {
            img.save(output_path)
                .map_err(|e| format!("Failed to save image: {e}"))?;
            if let Ok(meta) = std::fs::metadata(output_path) {
                if meta.len() == 6146 || meta.len() == 6479 || meta.len() == 14276 || meta.len() < 1200 {
                    let _ = std::fs::remove_file(output_path);
                    return Err("Rejected icon fallback as thumbnail".into());
                }
            }
            Ok(())
        } else {
            Err("Failed to create RgbImage".into())
        }
    };

    unsafe {
        CoUninitialize();
    }

    save_res
}

#[cfg(not(windows))]
pub fn extract_thumbnail_to_file(
    file_path: &std::path::Path,
    output_path: &std::path::Path,
    max_w: u32,
    max_h: u32,
) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let ffmpeg = valor_cast::find_binary("ffmpeg").ok_or("FFmpeg unavailable")?;
    let dir = output_path.parent().ok_or("Missing thumbnail directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let scale =
        format!("scale={max_w}:{max_h}:force_original_aspect_ratio=decrease:out_range=full");
    // Seek past opening titles. Short clips may only have a frame at the start.
    for seek in ["10", "0"] {
        let tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        let out = tmp.reopen().map_err(|e| e.to_string())?;
        let mut child = Command::new(&ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-threads",
                "1",
                "-ss",
                seek,
                "-i",
            ])
            .arg(file_path)
            .args([
                "-map",
                "0:V:0",
                "-frames:v",
                "1",
                "-vf",
                &scale,
                "-pix_fmt",
                "yuvj420p",
                "-threads",
                "1",
                "-q:v",
                "3",
                "-c:v",
                "mjpeg",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .stdout(out)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(12) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Thumbnail extraction timed out".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        if status.success() && tmp.as_file().metadata().is_ok_and(|m| m.len() > 0) {
            // Publish only complete frames to the thumbnail directory index.
            tmp.persist(output_path).map_err(|e| e.to_string())?;
            return Ok(());
        }
    }
    Err("No video frame available".into())
}

#[cfg(all(test, not(windows)))]
#[test]
fn thumbnail_extractor_handles_short_clips_and_failed_inputs() {
    let Some(ffmpeg) = valor_cast::find_binary("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("short clip.mp4");
    let poster = dir.path().join("frame.jpg");
    assert!(std::process::Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:duration=0.5",
            "-c:v",
            "mpeg4"
        ])
        .arg(&video)
        .status()
        .unwrap()
        .success());
    extract_thumbnail_to_file(&video, &poster, 384, 384).unwrap();
    assert_eq!(image::image_dimensions(&poster).unwrap(), (384, 216));
    let failed = dir.path().join("failed.jpg");
    std::fs::write(&video, b"invalid video").unwrap();
    assert!(extract_thumbnail_to_file(&video, &failed, 384, 384).is_err());
    assert!(!failed.exists());
}
