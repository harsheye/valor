"""Serve independent rate-limited direct and stored ZIP fixtures to libmpv."""

import http.server, threading, subprocess, os, sys, tempfile, time, re, zipfile, mmap, random, concurrent.futures, json, io
from pathlib import Path

d = Path(sys.argv[1]).resolve()
rate = int(sys.argv[2])
assert rate in (12, 32)
low, high = (
    (460 * 1500000, 490 * 1500000) if rate == 12 else (69 * 4000000, 77 * 4000000)
)
fixture = d / "check.mp4"
media = mmap.mmap(os.open(fixture, os.O_RDONLY), 0, access=mmap.ACCESS_READ)
name = "Test.S01E02.mp4"
buf = io.BytesIO()
with zipfile.ZipFile(buf, "w", zipfile.ZIP_STORED) as z:
    z.writestr(name, media)
archive = buf.getbuffer()


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def handle(self):
        try:
            super().handle()
        except (ConnectionResetError, BrokenPipeError):
            pass

    def log_message(self, *args):
        pass

    def do_GET(self):
        s = self.server
        size = len(s.data)
        match = re.fullmatch(r"bytes=(\d*)-(\d*)", self.headers.get("Range", ""))
        a, b = 0, size
        if match:
            if not match[1]:
                a = max(0, size - int(match[2]))
            else:
                a = int(match[1])
                if match[2]:
                    b = min(size, 1 + int(match[2]))
        if a >= b:
            return self.send_error(416)
        try:
            time.sleep(0.09)
            key = s.offset + 1048576
            with s.lock:
                reject = (
                    self.command == "GET"
                    and a <= key < b
                    and "drop" in s.events
                    and "503" not in s.events
                )
                if reject:
                    s.events.append("503")
            if reject:
                self.send_response(503)
                self.send_header("Retry-After", "1")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self.send_response(206 if match else 200)
            if match:
                self.send_header("Content-Range", f"bytes {a}-{b-1}/{size}")
            self.send_header("Content-Length", str(b - a))
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("ETag", '"fixture-v1"')
            self.end_headers()
            if self.command == "HEAD":
                return
            while a < b:
                end = min(a + 32768, b)
                if a < key < end:
                    end = key
                with s.lock:
                    if a == key and "drop" not in s.events:
                        s.events.append("drop")
                        self.close_connection = True
                        return
                    if low <= a - s.offset < high:
                        if not s.delay:
                            s.delay = time.monotonic() + 4.5
                            s.events.append("delay")
                        wait = s.delay - time.monotonic()
                    else:
                        wait = 0
                if wait > 0:
                    time.sleep(wait)
                with s.lock:
                    slot = max(time.monotonic(), s.available)
                    s.available = slot + (end - a) / 7000000
                time.sleep(max(0, slot - time.monotonic()))
                self.wfile.write(s.data[a:end])
                a = end
        except OSError:
            pass

    do_HEAD = do_GET


def run(job):
    rev, src, i = job
    label = f"{rev}-{src}-{i}"
    with tempfile.TemporaryDirectory(dir=d) as tmp, http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), Handler
    ) as s:
        s.lock = threading.Lock()
        s.events = []
        s.available = s.delay = 0
        s.data = media if src == "direct" else archive
        s.offset = 0 if src == "direct" else 30 + len(name)
        threading.Thread(target=s.serve_forever, args=(0.05,), daemon=True).start()
        url = Path(tmp) / "input"
        url.write_text(
            f"http://127.0.0.1:{s.server_port}/"
            + ("movie.mp4" if src == "direct" else "show.zip")
        )
        env = dict(
            os.environ,
            TMPDIR=tmp,
            FIXTURE=str(fixture),
            VALOR_ADAPTIVE_RANGES="1",
            VALOR_PLAYBACK_SOURCE=str(url),
            VALOR_PLAYBACK_SECONDS="600" if rate == 12 and i == 5 else "2",
            VALOR_TRIAL="adaptive",
        )
        with open(d / (label + ".log"), "w") as log:
            rc = subprocess.call(
                [d / rev, "--ignored", "--nocapture", "live_remote_playback_and_seeks"],
                env=env,
                stdout=log,
                stderr=subprocess.STDOUT,
                timeout=800,
            )
        s.shutdown()
        out = (d / (label + ".log")).read_text()
        times = re.findall(r"landed=([\d.]+)s", out)
        checked = re.findall(r"checked=(\d+)", out)
        ok = (
            rc == 0
            and s.events == ["drop", "503", "delay"]
            and len(times) == len(checked) == 4
            and int(checked[-1]) > 0
        )
        row = [
            label,
            ok,
            s.events,
            times,
            re.findall(r"stalls=(\d+), longest_gap_ms=(\d+)", out),
            checked[-1:],
            re.findall(r"buffer=([\d.]+) verified", out),
        ]
        print(json.dumps(row), flush=True)


if __name__ == "__main__":
    jobs = []
    rng = random.Random(710)
    for i in map(int, sys.argv[4]):
        block = [
            (rev, src, i)
            for rev in "af244eb 9b40732 8f3240a 33bec26 a1fd9cf 10a3c8d seek2".split()
            for src in ("direct", "zip")
        ]
        rng.shuffle(block)
        jobs += block
    with concurrent.futures.ThreadPoolExecutor(int(sys.argv[3])) as pool:
        list(pool.map(run, jobs))
