"""Run from the workspace with a seekable MP4 longer than 90 seconds.

python3 scripts/stress_remote.py /path/to/faststart.mp4
The fixture is served only over loopback. Use --shared to limit the entire link to 4.2 Mbps across connections.
"""
import argparse
import http.server
import io
import os
from pathlib import Path
import re
import subprocess
import threading
import time
import zipfile


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def setup(self):
        super().setup()
        with self.server.lock:
            self.server.connections += 1

    def handle(self):
        try:
            super().handle()
        except (ConnectionResetError, BrokenPipeError):
            # Seeking can close a keep-alive socket between requests.
            self.close_connection = True

    def log_message(self, *_):
        pass

    def do_GET(self):
        data = self.server.data
        size = len(data)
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
        with self.server.lock:
            requests = self.server.requests
            requests.append((a, b))
            n = sum(y-x > 128*1024 for x, y in requests) if b-a > 128*1024 else 0
        try:
            time.sleep(0.09)
            if self.server.unstable and n == 3:
                self.server.faults.append("503")
                self.send_response(503)
                self.send_header("Retry-After", "1")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self.send_response(206 if match else 200)
            if match:
                self.send_header("Content-Range", f"bytes {a}-{b-1}/{size}")
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(b-a))
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("ETag", '"fixture-v1"')
            self.end_headers()
            if self.command == "HEAD":
                return
            for i in range(a, b, 32768):
                if i - a == getattr(self.server, "stall_at", None):
                    time.sleep(10)
                if self.server.unstable and i-a == 65536:
                    if n == 1:
                        self.close_connection = True
                        self.server.faults.append("disconnect")
                        return
                    if n == 5:
                        self.server.faults.append("stall")
                        time.sleep(4.5)
                chunk = data[i:min(b, i+32768)]
                if self.server.shared:
                    with self.server.lock:
                        slot = max(time.monotonic(), self.server.available)
                        elapsed = slot - self.server.started
                        rate = 524288
                        if self.server.vary:
                            rate = 196608 if 2 <= elapsed < 6 else 786432
                            self.server.rates.add(rate)
                        self.server.available = slot + len(chunk) / rate
                    time.sleep(max(0, slot - time.monotonic()))
                self.wfile.write(chunk)
                if not self.server.shared:
                    time.sleep(0.0625)
        except OSError:
            pass

    do_HEAD = do_GET


def run(binary, path, data, unstable, shared, scrub, vary):
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.faults, server.shared, server.available = [], shared or vary, 0
        server.connections, server.vary, server.rates = 0, vary, set()
        server.started = time.monotonic()
        server.data, server.unstable = data, unstable
        server.requests, server.lock = [], threading.Lock()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/{path}"
        print(path, "unstable" if unstable else "slow", flush=True)
        env = dict(os.environ, VALOR_STRESS_URL=url)
        if scrub:
            env["VALOR_STRESS_SCRUB"] = "1"
        else:
            env.pop("VALOR_STRESS_SCRUB", None)
        try:
            result = subprocess.run(
                [binary, "--ignored", "--nocapture", "service::tests::rapid_remote_skips"],
                env=env, timeout=135,
            )
            return result.returncode
        finally:
            server.shutdown()
            print("connections", server.connections, "rates", sorted(server.rates), flush=True)
            print("faults", server.faults, "requests", len(server.requests), "first ranges", server.requests[:6], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("clip", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--case", choices=["slow", "unstable", "both"], default="both")
    parser.add_argument("--shared", action="store_true")
    parser.add_argument("--scrub", action="store_true",
                        help="Scrub every 20 ms and resize both caches between bursts")
    parser.add_argument("--vary", action="store_true",
                        help="Drop shared capacity from 6.3 to 1.6 Mbps for four seconds, then recover")
    args = parser.parse_args()
    binary = args.binary
    if not binary:
        import json
        result = subprocess.check_output([
            "cargo", "test", "--locked", "-p", "valor-player", "--lib",
            "--no-run", "--message-format=json",
        ], text=True)
        binary = next(obj["executable"] for obj in map(json.loads, result.splitlines())
                      if obj.get("executable") and obj["target"]["name"] == "valor_player")
    tests = subprocess.check_output([binary, "--list", "--ignored"], text=True)
    if "service::tests::rapid_remote_skips: test" not in tests.splitlines():
        parser.error("binary does not contain the remote playback stress test")
    video = args.clip.read_bytes()
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_STORED) as archive:
        archive.writestr("episode.S01E01.mp4", video)
    failures = 0
    for unstable in [False, True]:
        if args.case == ("slow" if unstable else "unstable"):
            continue
        for path, data in [("movie.mp4", video), ("episodes.zip", buf.getvalue())]:
            failures += run(binary, path, data, unstable, args.shared, args.scrub, args.vary) != 0
    raise SystemExit(failures)

