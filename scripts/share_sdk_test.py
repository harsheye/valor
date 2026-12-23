"""Run via the ignored share_compat client_sdks Rust test, using its temporary catalog."""
from urllib.parse import quote
from urllib.parse import urljoin
import os
import subprocess
import sys

import requests
from jellyfin_apiclient_python import JellyfinClient
from plexapi.server import PlexServer
from webdav3.client import Client

url = sys.argv[1]
# All clients address the same listener and use the same source IP.
native = requests.get(url + "/api/valor/handshake").json()
assert native["changes_v1"] and native["server_pubkey"]
assert requests.options(url).headers["DAV"] == "1"
assert requests.request("PROPFIND", url).status_code == 401
dav = Client({"webdav_hostname": url, "webdav_login": "alice", "webdav_password": "example"})
assert set(dav.list("/")) == {"Movies/", "TV/"}
files = dav.list("/Movies/")
assert len(files) == 1 and files[0].startswith("Test _ Film"), files
dav_url = url + "/Movies/" + files[0]
assert requests.get(dav_url, auth=("alice", "example"), headers={"Range":"bytes=4-7"}).content == b"ftyp"
assert requests.put(dav_url, auth=("alice", "example")).status_code == 405
client = JellyfinClient()
client.config.app("Valor test", "1.0", "test", "test-id")
client.config.data["auth.ssl"] = False
client.auth.connect_to_address(url)
auth = client.auth.login(url, "alice", "example")
key = auth["AccessToken"]
client.config.data["auth.server"] = url
api = client.jellyfin
views = api.get_views()["Items"]
assert len(views) == 2, views
headers = {"X-Emby-Token": key}
shows = requests.get(url + "/Items?IncludeItemTypes=Series", headers=headers).json()
show = shows["Items"][0]["Id"]
season = api.get_seasons(show)["Items"][0]["Id"]
episode = api.get_episodes(show, season)["Items"][0]
assert episode["IndexNumber"] == 2
item = api.get_item(episode["Id"])
assert api.get_play_info(item["Id"])["MediaSources"][0]["SupportsDirectPlay"]
video = f"{url}/Videos/{item['Id']}/stream.mkv?api_key={key}"
response = requests.get(video, headers={"Range": "bytes=2-6"})
assert response.status_code == 206 and response.content == b"23456"
assert requests.head(video).headers["Content-Length"] == "16"
assert requests.get(video, headers={"Range": "bytes=50-"}).status_code == 416

plex_key = os.environ["TEST_PLEX_KEY"]
plex = PlexServer(url, plex_key)
assert len(plex.library.sections()) == 2
plex_json = requests.get(url + "/library/sections", headers={"Accept": "application/json", "X-Plex-Token": plex_key})
xml = requests.get(url + "/library/sections", headers={"Accept": "application/json;q=0.1, application/xml", "X-Plex-Token": plex_key})
assert xml.headers["Content-Type"].startswith("application/xml")
assert plex_json.json()["MediaContainer"]["size"] == 2
assert requests.get(url + "/emby/Users/Me", headers=headers).json()["Id"] == auth["User"]["Id"]
assert requests.get(url + "/api/valor/handshake").json()["cipher"] == native["cipher"]
movie = plex.library.section("Movies").all()[0]
assert movie.title == "Test & Film"
assert movie.summary == "A & B <test>"
assert movie.genres[0].tag == "Drama"
assert movie.directors[0].tag == "Director Example"
assert movie.roles[0].role == "Lead"
ph = {"Accept": "application/json", "X-Plex-Token": plex_key}
def plex_get(path, **params):
    result = requests.get(url + path, headers=ph, params=params, timeout=5)
    result.raise_for_status()
    return result.json()["MediaContainer"]

assert plex_get("/search", query="Private")["size"] == 0
hit = plex_get("/library/search", query="Film")["Metadata"][0]
assert hit["summary"] == movie.summary
assert hit["Media"][0]["Part"][0]["Stream"][0]["codec"] == "h264"
assert requests.get(url + "/:/timeline", params={"ratingKey":movie.ratingKey, "state":"paused", "time":1250}, headers=ph).status_code == 204
assert plex_get("/library/onDeck")["Metadata"][0]["viewOffset"] == 1250
assert requests.get(url + "/:/scrobble", params={"key":movie.ratingKey}, headers=ph).status_code == 204
assert plex_get("/library/onDeck")["size"] == 0
assert plex_get("/library/metadata/" + str(movie.ratingKey))["Metadata"][0]["viewCount"] == 1
part = movie.media[0].parts[0]
master = movie.getStreamURL(protocol="hls")
playlist = requests.get(master, timeout=10)
assert playlist.status_code == 200 and "#EXT-X-STREAM-INF" in playlist.text
media = urljoin(master, next(s for s in playlist.text.splitlines() if not s.startswith("#")))
fragments = requests.get(media, timeout=10).text
assert "#EXT-X-MAP" in fragments
first = urljoin(media, next(s for s in fragments.splitlines() if not s.startswith("#")))
assert b"moof" in requests.get(first, timeout=10).content
assert requests.get(first.split("?")[0]).status_code == 401
response = requests.get(url + part.key, headers={"X-Plex-Token": plex_key, "Range": "bytes=4-7"})
assert response.status_code == 206 and response.content == b"ftyp"
movies = requests.get(url + "/Items?IncludeItemTypes=Movie", headers=headers).json()
assert movies["TotalRecordCount"] == 1
assert movies["Items"][0]["ProviderIds"]["Tmdb"] == "123"
movie_id = movies["Items"][0]["Id"]
detail = movies["Items"][0]
assert detail["Overview"] == movie.summary and detail["Genres"] == ["Drama"]
assert detail["People"][1]["Role"] == "Lead" and detail["ProviderIds"]["Imdb"] == "tt1234567"
assert not detail["UserData"]["Played"]
assert requests.get(url + "/Items/Counts", headers=headers).json()["MovieCount"] == 1
assert requests.get(url + "/Search/Hints?SearchTerm=Film", headers=headers).json()["SearchHints"][0]["ItemId"] == movie_id
assert requests.get(url + "/Search/Hints?SearchTerm=Private", headers=headers).json()["TotalRecordCount"] == 0
for source in (f"{url}/Videos/{movie_id}/stream.mp4?api_key={key}",
               f"{url}{part.key}?X-Plex-Token={plex_key}",
               url.replace("http://", "http://alice:example@") + "/Movies/" + quote(files[0])):
    frame = subprocess.check_output([
        "ffmpeg", "-v", "error", "-ss", "1.5", "-i", source, "-frames:v", "1",
        "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
    ], timeout=15)
    assert len(frame) == 320 * 180 * 3
series = plex.library.section("TV Shows").all()[0]
assert series.seasons()[0].episodes()[0].index == 2
assert requests.post(url + "/Sessions/Logout", headers=headers).status_code == 204
assert requests.get(video).status_code == 401
