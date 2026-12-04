import json
from stalker_tui.config import load_config
from stalker_tui.lib.stalker import StalkerPortal

cfg = load_config()
portal = StalkerPortal(portal_url=cfg["portal_url"], mac=cfg["mac"])
portal.handshake()
portal.get_profile()

def test_query(type_param, search_query='', fav=False):
    url = f"{portal.portal_url}/stalker_portal/server/load.php"
    params = {
        "type": type_param,
        "action": "get_ordered_list",
        "JsHttpRequest": "1-xml",
        "p": 1
    }
    if type_param == "vod": params["category"] = "*"
    else: params["genre"] = "*"

    if search_query: params["search"] = search_query
    if fav: params["fav"] = 1

    res = portal.make_request_with_retries(url, params=params, headers=portal.generate_headers(include_auth=True))
    data = portal.safe_json_parse(res)
    items = data.get("js", {}).get("data", [])
    print(f"type={type_param}, search={search_query}, fav={fav} -> {len(items)} items")

test_query("vod", search_query="batman")
test_query("vod", search_query="avatar")
test_query("vod", fav=True)
test_query("vod")
