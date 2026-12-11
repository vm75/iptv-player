#!/usr/bin/env python3
"""Opt-in authorized A2 server smoke. Never prints tokens or signed media URLs.

Run the standalone server first. Pass the private configuration path and client ID.
Catalog IDs are read from MEDIA_HUB_M6_* environment variables, as in the M6 smoke.
Without --media, resolve and release links but don't open the streams.
"""
import argparse
import json
import os
import sys
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import Request, urlopen


def run(config_path, client_id, read_media):
    with open(config_path, encoding="utf-8") as f:
        config = json.load(f)
    grant = next(c for c in config["clients"] if c["id"] == client_id)
    base = "http://" + config["listen"] + "/api/v1"
    token = grant["token"]

    def api(method, path, payload=None):
        data = None if payload is None else json.dumps(payload).encode()
        request = Request(base + path, method=method, data=data,
                          headers={"Authorization": "Bearer " + token,
                                   "Content-Type": "application/json"})
        try:
            with urlopen(request, timeout=120) as response:
                return json.load(response)
        except HTTPError as e:
            # Do not include the request body, provider response or credentials.
            raise RuntimeError(f"{method} {path.split('?')[0]}: HTTP {e.code}") from None
        except (URLError, TimeoutError):
            raise RuntimeError(f"{method} {path.split('?')[0]}: request failed") from None

    def expect(condition, message):
        if not condition:
            raise RuntimeError(message)

    def query(path, **params):
        return path + "?" + urlencode(params)

    def play(kind, title_id, **extra):
        lease = api("POST", "/playback", {"kind": kind, "id": title_id, **extra})
        path = f"/playback/{lease['id']}"
        try:
            expect(urlsplit(lease["url"]).scheme in ("http", "https"), "Invalid media URL")
            if read_media:
                try:
                    req = Request(lease["url"], headers={"User-Agent": lease["user_agent"],
                                                        "Range": "bytes=0-4095"})
                    with urlopen(req, timeout=15) as response:
                        expect(bool(response.read(4096)), "Empty media response")
                except (HTTPError, URLError, TimeoutError):
                    raise RuntimeError("Media read failed (URL omitted)") from None
            print(kind + " playback link resolved" + (" and media read" if read_media else ""))
        finally:
            # Do not alter the existing watched/resume state during a smoke check.
            api("DELETE", path)

    expect(api("GET", "/health")["status"] == "ready", "Server not ready")
    expect(api("GET", "/portals")[0]["id"] == grant["account"], "Wrong account")
    expect(api("GET", "/profiles")[0]["account"] == grant["account"], "Wrong profile scope")
    api("POST", "/portals/" + grant["account"] + "/connection", {})
    for kind, prefix in (("live","LIVE"),("movie","MOVIE"),("series","SERIES")):
        category = os.environ[f"MEDIA_HUB_M6_{prefix}_CATEGORY"]
        title_id = os.environ[f"MEDIA_HUB_M6_{prefix}_ID"]
        api("POST", "/catalog/refresh", {"kind":kind})
        api("POST", "/catalog/refresh", {"kind":kind,"category":category})
        row = api("GET", query("/watch",kind=kind,id=title_id))
        expect(row["id"] == title_id, "Catalog item missing")
        api("GET", query("/details",kind=kind,id=title_id))
        if kind == "live":
            api("GET", query("/epg",id=title_id,force="true"))
            if not os.environ.get("MEDIA_HUB_M6_SKIP_LIVE_MEDIA"):
                play(kind,title_id)
        elif kind == "movie":
            play(kind,title_id)
        else:
            api("POST", "/series", {"id":title_id})
            hierarchy = api("GET", query("/series",id=title_id))
            expect(hierarchy["complete"] and bool(hierarchy["episodes"]), "Incomplete series")
            episodes = hierarchy["episodes"]
            if os.environ.get("MEDIA_HUB_M6_EXPECT_SEASONS"):
                expect(len({e["season"] for e in episodes}) ==
                       int(os.environ["MEDIA_HUB_M6_EXPECT_SEASONS"]), "Season count differs")
            if os.environ.get("MEDIA_HUB_M6_EXPECT_EPISODES"):
                expect(len(episodes) == int(os.environ["MEDIA_HUB_M6_EXPECT_EPISODES"]), "Episode count differs")
            first = episodes[0]
            play(kind,title_id,season=first["season"],episode=first["id"])
        print(kind + " catalog and metadata passed")
    for kind in ("live","movie"):
        api("POST", "/portal-favorites", {"kind":kind})
    api("GET", "/portal-favorites")
    api("GET", "/history")
    print("A2 authorized server smoke passed")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("config", help="Private server JSON path")
    p.add_argument("client", help="Configured client ID")
    p.add_argument("--media", action="store_true", help="Read a small amount of each authorized stream")
    args = p.parse_args()
    try:
        run(args.config, args.client, args.media)
    except RuntimeError as e:
        print(str(e), file=sys.stderr)
        sys.exit(1)
    except (OSError, ValueError, KeyError, StopIteration, TypeError):
        print("Invalid configuration, missing environment variable, or unexpected response", file=sys.stderr)
        sys.exit(1)
