"""Run from the workspace root. Requires ffmpeg and libmpv, uses only loopback."""
import http.server
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading

from stress_remote import Handler


def run(binary, data, stall):
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.data = data
        server.connections = 0
        server.requests = []
        server.lock = threading.Lock()
        server.unstable = server.shared = False
        # Stop after the first complete GOP, leaving a partial GOP to drain.
        server.stall_at = 80 * 32768 if stall else None
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        env = dict(os.environ, VALOR_STRESS_URL=f"http://127.0.0.1:{server.server_port}/test.mp4")
        env.pop("VALOR_TEST_STALL", None)
        if stall:
            env["VALOR_TEST_STALL"] = "1"
        print("RAM-only forced stall" if stall else "Disk-backed repeated skips", flush=True)
        try:
            subprocess.run([binary, "--ignored", "--exact", "service::tests::playback_buffering_and_skips"],
                           env=env, check=True, timeout=45)
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    result = subprocess.check_output([
        "cargo", "test", "--locked", "-p", "valor-player", "--lib", "--no-run", "--message-format=json",
    ], text=True)
    binary = next(obj["executable"] for obj in map(json.loads, result.splitlines())
                  if obj.get("executable") and obj["target"]["name"] == "valor_player")
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "test.mp4"
        subprocess.run([
            "ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=384x216:rate=24",
            "-t", "120", "-c:v", "libx264", "-preset", "ultrafast", "-g", "480", "-sc_threshold", "0",
            "-movflags", "faststart", path,
        ], check=True)
        data = path.read_bytes()
    for stall in (False, True):
        run(binary, data, stall)
