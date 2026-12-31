"""Single range worker. No config files, extractors, credentials or media URLs on argv."""
import sys
from yt_dlp import YoutubeDL
from yt_dlp.downloader.http import HttpFD

url, validator, span = sys.stdin.buffer.read().decode().split("\n")
start, end, total = map(int, span.split())
expected = f"bytes {start}-{end}/{total}"


class CheckedDownloader(YoutubeDL):
    def urlopen(self, req):
        response = super().urlopen(req)
        if (response.status != 206 or response.headers.get("Content-Range") != expected
                or response.headers.get("Content-Encoding", "identity") != "identity"
                or (validator and response.headers.get("ETag", validator) != validator)):
            response.close()
            sys.exit(4)
        return response


opts = dict(quiet=True, no_warnings=True, noprogress=True, cachedir=False,
            retries=0, socket_timeout=10, nopart=True, continuedl=False)
headers = {"Range": f"bytes={start}-{end}", "Accept-Encoding": "identity"}
if validator and not validator.startswith("W/"):
    headers["If-Range"] = validator
with CheckedDownloader(opts, auto_init=False) as ydl:
    if not HttpFD(ydl, opts).real_download("-", dict(url=url, http_headers=headers)):
        sys.exit(3)
