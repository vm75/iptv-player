import json
from stalker_tui.config import load_config
from stalker_tui.lib.stalker import StalkerPortal

cfg = load_config()
portal = StalkerPortal(portal_url=cfg["portal_url"], mac=cfg["mac"])
portal.handshake()
portal.get_profile()

def search_api(type_param, query):
    url = f"{portal.portal_url}/stalker_portal/server/load.php"
    params = {
        "type": type_param,
        "action": "get_ordered_list",
        "search": query,
        "JsHttpRequest": "1-xml",
        "p": 1
    }
    if type_param == "vod":
        params["category"] = "*"
    else:
        params["genre"] = "*"
    print(f"Searching {type_param} for '{query}'...")
    res = portal.make_request_with_retries(url, params=params, headers=portal.generate_headers(include_auth=True))
    data = portal.safe_json_parse(res)
    items = data.get("js", {}).get("data", [])
    print(f"Found {len(items)} items")

search_api("vod", "batman")
search_api("itv", "news")
