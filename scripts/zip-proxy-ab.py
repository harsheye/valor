"""Compare stock, coalesced and parallel ZIP reads in a disposable Cargo workspace."""
from pathlib import Path
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MODES = {"current": None, "stock": (1, 1), "batch": (1, 8), "parallel": (8, 8)}


def compare(lab, url, modes):
    crates = ["valor-core", "valor-player"]
    for name in crates:
        shutil.copytree(ROOT / "crates" / name, lab / "crates" / name)
    shutil.copyfile(ROOT / "Cargo.lock", lab / "Cargo.lock")
    manifest = (ROOT / "Cargo.toml").read_text()
    manifest = re.sub(r"(?ms)^members = \[.*?^\]", 'members = ["crates/valor-core", "crates/valor-player"]', manifest)
    (lab / "Cargo.toml").write_text(manifest)
    source = lab / "crates/valor-player/src/remote_zip/prefetch.rs"
    original = source.read_text()
    policy = "let length = plan.length;"
    batch = "if batch_pages > 1 {"
    if any(original.count(marker) != 1 for marker in (policy, batch)):
        sys.exit("Scheduler changed. Review the experiment before running.")
    expected = None
    for mode in modes:
        variant = original
        label = "adaptive five-second ranges"
        if MODES[mode]:
            workers, pages = MODES[mode]
            pressure = "self.prefetch.pressure.load(Ordering::Relaxed)"
            variant = variant.replace(policy, f"let workers = if {pressure} {{ {workers} }} else {{ workers }};\n        " + policy)
            variant = variant.replace(batch, f"let batch_pages = if {pressure} {{ {pages} }} else {{ batch_pages }};\n        " + batch)
            label = f"{workers} background worker(s), {pages * 512} KiB batches"
        source.write_text(variant)
        print(f"{mode}: {label}", flush=True)
        subprocess.run(["cargo", "build", "--offline", "--quiet", "--target-dir", str(lab / "target"),
                        "-p", "valor-player", "--example", "zip_proxy_bench"], cwd=lab, check=True,
                       env={**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0"})
        exe = lab / "target/debug/examples/zip_proxy_bench"
        output = subprocess.check_output([exe], input=url, cwd=lab, text=True, timeout=180)
        print(output, flush=True, end="")
        checksum = re.search(r"(?m)^([a-f0-9]{64})  -$", output)
        if not checksum or (expected and expected != checksum[1]):
            sys.exit("Missing or different decoded checksum")
        expected = checksum[1]


if __name__ == "__main__":
    modes = sys.argv[1:] or list(MODES)
    if not set(modes).issubset(MODES):
        sys.exit("Choose current, stock, batch or parallel")
    url = sys.stdin.readline().strip()
    if not url.startswith("https://"):
        sys.exit("Supply an HTTPS ZIP URL on stdin")
    with tempfile.TemporaryDirectory(prefix="valor-proxy-ab-") as directory:
        compare(Path(directory), url, modes)
