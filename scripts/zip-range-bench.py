"""Bounded CLI experiment for a ZIP beginning with a stored-block DEFLATE MKV.
Read one signed HTTPS URL on stdin. Never save media or print the URL.
"""
import concurrent.futures as futures
import hashlib
import re
import struct
import subprocess
import sys
import time
import urllib.parse

BLOCK = 32768
STRIDE = BLOCK + 5
MIB = 1024**2


def fetch(start, length, tag=None):
    # Feed secrets through stdin, not the process list. Refuse full-body responses.
    args = ["curl", "-q", "-gsSf", "--proto", "=https", "--max-time", "35",
            "--max-filesize", str(length), "-r", f"{start}-{start+length-1}",
            "-H", "Accept-Encoding: identity", "-D", "-", "-K", "-"]
    if tag:
        args.extend(["-H", "If-Range: " + tag])
    out = subprocess.run(args, input=config, capture_output=True)
    if out.returncode:
        raise ValueError(f"curl error {out.returncode} at offset {start}")
    headers, _, data = out.stdout.partition(b"\r\n\r\n")
    if b"Connection established" in headers:
        headers, _, data = data.partition(b"\r\n\r\n")
    fields = dict((k.lower(), v.strip()) for k, v in
                  (line.split(": ", 1) for line in headers.decode("latin1").splitlines() if ": " in line))
    match = re.fullmatch(rf"bytes {start}-{start+length-1}/(\d+)", fields.get("content-range", ""))
    if not match or b" 206" not in headers.splitlines()[0] or len(data) != length:
        raise ValueError("Range ignored or incomplete")
    if tag and (fields.get("etag") != tag or int(match[1]) != total):
        raise ValueError("Source changed")
    return data, fields.get("etag"), int(match[1])


def segment(start_block, blocks):
    data, _, _ = fetch(offset + start_block*STRIDE, blocks*STRIDE, etag)
    decoded = bytearray()
    for i in range(0, len(data), STRIDE):
        if data[i:i+5] != b"\x00\x00\x80\xff\x7f":
            raise ValueError("Not a supported stored DEFLATE block")
        decoded.extend(data[i+5:i+STRIDE])
    return decoded


def trial(mode):
    workers = {"single": 1, "priority": 8}.get(mode)
    if workers is None:
        if mode not in ("1", "2", "4", "8"):
            sys.exit("Choose single, priority, 1, 2, 4 or 8")
        workers = int(mode)
    sizes = {"single": [32], "priority": [1]*4 + [4]*7}.get(mode, [4]*8)
    digest = hashlib.sha256()
    clock = time.monotonic
    start = clock()
    ready = {}
    cursor = 0
    first = None
    with futures.ThreadPoolExecutor(max_workers=workers) as pool:
        jobs = {}
        begin = 0
        for i, size in enumerate(sizes):
            blocks = size*MIB//BLOCK
            jobs[pool.submit(segment, begin, blocks)] = i
            begin += blocks
        for job in futures.as_completed(jobs):
            ready[jobs[job]] = job.result()
            while cursor in ready:
                part = ready.pop(cursor)
                if cursor == 0 and not part.startswith(bytes.fromhex("1a45dfa3")):
                    raise ValueError("No Matroska header")
                digest.update(part)
                cursor += 1
                if first is None and sum(sizes[:cursor]) >= 4:
                    first = clock()-start
    elapsed = clock()-start
    startup = "n/a" if mode == "single" else f"{first:.2f}s"
    print(f"{mode:>8} {workers:2} workers   4 MiB ready {startup:>6}   "
          f"32 MiB {elapsed:5.2f}s   {32*MIB/elapsed/1e6:5.2f} MB/s   {digest.hexdigest()}", flush=True)
    return digest.digest()


if __name__ == "__main__":
    url = sys.stdin.readline().strip()
    if urllib.parse.urlsplit(url).scheme != "https" or re.search(r'[\x00-\x20"\\]', url):
        sys.exit("Expected one HTTPS URL")
    config = f'url = "{url}"\n'.encode()
    try:
        head, etag, total = fetch(0, 4096)
        if not etag or etag.startswith("W/") or head[:4] != b"PK\x03\x04" or head[8:10] != b"\x08\0":
            sys.exit("Expected a stable ZIP with DEFLATE first entry")
        offset = 30 + sum(struct.unpack_from("<HH", head, 26))
        print(f"206 ZIP {total} bytes, payload at {offset}", flush=True)
        ref = None
        for mode in sys.argv[1:] or ["single", "1", "2", "4", "8", "priority"]:
            result = trial(mode)
            if ref and result != ref:
                sys.exit("Decoded data mismatch")
            ref = result
    except ValueError as error:
        sys.exit(str(error))
