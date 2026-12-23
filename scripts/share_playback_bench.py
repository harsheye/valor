"""Run with cargo test -p valor-app --lib playback_benchmark -- --ignored --nocapture."""
from pathlib import Path
from statistics import median
from time import perf_counter
from urllib.parse import urljoin
import json
import os
import re
import shutil
import subprocess
import sys
import requests

fixtures = Path(__file__).resolve().parents[1] / "crates/valor-app/tests/fixtures"


def ff(*args):
    return subprocess.check_output(["ffmpeg", "-v", "error", "-y", *args], timeout=90)


def generate(folder):
    shutil.copy(fixtures / "valor-p7.mkv", folder)
    base = folder / "remux.mkv"
    ff("-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=24", "-f", "lavfi", "-i",
       "sine=frequency=440:sample_rate=48000", "-t", "12", "-c:v", "libx264", "-preset",
       "veryfast", "-g", "48", "-bf", "0", "-sc_threshold", "0", "-c:a", "aac", "-ac", "2", base)
    tones = "|".join(f"0.1*sin(2*PI*{200+i*100}*t)" for i in range(8))
    ff("-i", base, "-f", "lavfi", "-i", f"aevalsrc={tones}:s=48000:c=7.1", "-t", "12",
       "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "pcm_s24le", folder / "surround.mkv")
    ff("-i", base, "-t", "2", "-vf", "scale=640:360", "-an", "-c:v", "libx265", "-preset",
       "ultrafast", "-x265-params", "log-level=error:bframes=0", folder / "hevc.mkv")


    ff("-f", "lavfi", "-i", "testsrc2=size=3840x2160:rate=24", "-t", "1", "-pix_fmt", "yuv420p10le",
       "-color_trc", "smpte2084", "-colorspace", "bt2020nc", "-color_primaries", "bt2020",
       "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "bframes=0:log-level=error", folder / "uhd.mkv")


if sys.argv[1] == "generate":
    generate(Path(sys.argv[2]))
    sys.exit()

folder = Path(os.environ["VALOR_MEDIA_DIR"])
base = sys.argv[1]
client = requests.Session()
client.headers.update({"X-Emby-Token": client.post(base + "/Users/AuthenticateByName",
                       json={"Username": "alice", "Pw": "example"}).json()["AccessToken"]})
items = client.get(base + "/Items?Recursive=true").json()["Items"]
ids = {item["Name"]: item["Id"] for item in items}


def info(name, audio="aac", direct="mp4", ranges=""):
    profile = {"DirectPlayProfiles": [{"Type": "Video", "Container": direct, "VideoCodec": "h264,hevc"}],
               "TranscodingProfiles": [{"Type": "Video", "Protocol": "hls", "Container": "mp4",
                                         "VideoCodec": "h264", "AudioCodec": audio, "MaxAudioChannels": "8"}]}
    if ranges:
        profile["CodecProfiles"] = [{"Type": "Video", "Codec": "hevc", "Conditions": [
            {"Property": "VideoRangeType", "Condition": "EqualsAny", "Value": ranges}]}]
    result = client.post(f"{base}/Items/{ids[name]}/PlaybackInfo", json={"DeviceProfile": profile}).json()
    assert result.get("MediaSources"), (name, result)
    return result["MediaSources"][0]


def fetch(url):
    r = requests.get(url, timeout=60)
    assert r.status_code == 200, (r.status_code, url.split("?")[0])
    return r.content


def timed(fn, n=5):
    samples = []
    for _ in range(n):
        start = perf_counter()
        result = fn()
        samples.append(round((perf_counter() - start) * 1000, 3))
    return median(samples), result


def direct(name):
    return client.get(f"{base}/Videos/{ids[name]}/stream.mkv").content


def hls(name, audio, upstream=False):
    start = perf_counter()
    if upstream:
        master = f"{reference}/{name}/master.m3u8"
    else:
        source = info(name, audio)
        master = base + source["TranscodingUrl"]
    media = urljoin(master, [x for x in fetch(master).decode().splitlines() if not x.startswith("#")][0])
    playlist = fetch(media).decode()
    init = fetch(urljoin(media, re.search('URI="([^"]+)"', playlist)[1]))
    urls = [urljoin(media, x) for x in playlist.splitlines() if not x.startswith("#")]
    parts = [fetch(urls[0])]
    first = (perf_counter() - start) * 1000
    parts.extend(fetch(u) for u in urls[1:])
    return first, init + b"".join(parts), len(parts)


def streams(path):
    return json.loads(subprocess.check_output(["ffprobe", "-v", "quiet", "-show_streams",
                    "-of", "json", path]))["streams"]


reference = os.environ["REFERENCE_SERVER"]
original = direct("valor-p7")
assert original == (fixtures / "valor-p7.mkv").read_bytes()
expected = (fixtures / "valor-81.mkv").read_bytes()
assert info("valor-p7", direct="mkv", ranges="DOVIWithEL")["MediaStreams"][0]["DvProfile"] == 7
dv = info("valor-p7", direct="mkv", ranges="DOVIWithHDR10|HDR10")
url = base + dv["DirectStreamUrl"]
assert dv["MediaStreams"][0]["DvProfile"] == 8
assert requests.get(url.split("?")[0]).status_code == 401
elapsed, converted = timed(lambda: fetch(url), 15)
assert converted == expected and len(expected) == len(original)
upstream, check = timed(lambda: fetch(reference + "/dv"), 15)
assert check == expected
print("CARAMEL HTTP DV", upstream, flush=True)
# Both use fresh connections and identical HTTP clients. Alternate order.
for length in (65536, 1048576, (folder / "remux.mkv").stat().st_size):
    choices = [reference + "/direct", f"{base}/Videos/{ids['remux']}/stream.mkv"]
    elapsed_ms = [[], []]
    for n in range(16):
        responses = {}
        for i in [n%2, 1-n%2]:
            before = perf_counter()
            r = requests.get(choices[i], headers={"X-Emby-Token": client.headers["X-Emby-Token"], "Range": f"bytes=0-{length-1}"})
            responses[i] = r.content
            if n: elapsed_ms[i].append((perf_counter() - before) * 1000)
            assert r.status_code == 206
        assert responses[0] == responses[1]
    print("RANGE", len(responses[0]), [round(median(v),3) for v in elapsed_ms], flush=True)
for start in range(0, len(original), 113):
    result = requests.get(url, headers={"Range": f"bytes={start}-{start + 168}"})
    assert result.status_code == 206 and result.content == expected[start:start+169]
print("DV", len(converted), "bytes", elapsed, "ms", len(range(0, len(original), 113)), "ranges", flush=True)
assert info("remux", direct="mkv")["SupportsDirectPlay"]
for name, audio in [("remux", "aac"), ("surround", "flac"), ("hevc", "aac"), ("uhd", "aac")]:
    path = folder / f"{name}.mkv"
    elapsed, raw = timed(lambda: direct(name))
    assert raw == path.read_bytes()
    print("ORIGINAL", name, len(raw), elapsed, flush=True)
    timings = [[], []]
    starts = [[], []]
    for trial in range(6):
        for ref in (trial%2, 1-trial%2):
            start = perf_counter()
            latency, payload, count = hls(name, audio, ref)
            total = (perf_counter()-start)*1000
            if ref:
                upstream_bytes = payload
            else:
                data = payload
            if trial:
                timings[ref].append(round(total, 3))
                starts[ref].append(round(latency, 3))
            else:
                print("COLD", name, ref, round(total, 3), round(latency, 3), flush=True)
        if name in ("remux", "surround"):
            assert data == upstream_bytes
    trials, first = timings[0], starts[0]
    print("CARAMEL", name, len(upstream_bytes), timings[1], starts[1], flush=True)
    out = folder / f"{name}-output.mp4"
    out.write_bytes(data)
    tracks = streams(out)
    print("HTTP", name, len(data), count, trials, first,
          [(t["codec_name"], t.get("channels"), t.get("width")) for t in tracks], flush=True)
    assert tracks[0]["codec_name"] == "h264"
    if name == "uhd":
        print("UHD", {k:tracks[0].get(k) for k in ("width","height","color_transfer","color_primaries","pix_fmt")}, flush=True)
        assert tracks[0]["width"] <= 1920 and tracks[0].get("color_transfer") == "bt709"
    ff("-i", out, "-map", "0:v", "-f", "null", "-")
    if name in ("remux", "surround"):
        assert data == (folder / f"{name}-reference.mp4").read_bytes()
        def video_hash(file):
            return ff("-i", file, "-map", "0:v", "-f", "hash", "-")
        assert video_hash(out) == video_hash(path)
        assert tracks[1]["codec_name"] == audio
        if name == "surround":
            assert tracks[1]["channels"] == 8
            def pcm(file):
                return ff("-i", file, "-map", "0:a", "-f", "s24le", "-")
            a, b = pcm(path), pcm(out)
            print("PCM", len(a), len(b), a == b, flush=True)
            # FLAC completes a fixed-size final block. Only trailing zeroes are valid.
            assert b.startswith(a) and len(b)-len(a)<4096*24 and not any(b[len(a):])
            _, lpcm, _ = hls(name, "lpcm")
            pcm_out = folder / "lpcm.mp4"
            pcm_out.write_bytes(lpcm)
            samples = pcm(pcm_out)
            print("LPCM", len(lpcm), len(samples), a == samples, flush=True)
            assert samples == a
        def baseline():
            return ff("-i", path, "-c:v", "copy", "-c:a", "copy" if name=="remux" else "flac",
                      "-strict", "-2", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "-")
        millis, other = timed(baseline)
        print("FFMPEG", name, len(other), millis, flush=True)
