import json
from stalker_tui.config import load_config
from stalker_tui.lib.stalker import StalkerPortal

cfg = load_config()
portal = StalkerPortal(portal_url=cfg["portal_url"], mac=cfg["mac"])
portal.handshake()
portal.get_profile()

url = f"{portal.portal_url}/stalker_portal/server/load.php"

def try_fav(type_param):
    params = {
        "type": type_param,
        "action": "get_ordered_list",
        "fav": 1,
        "JsHttpRequest": "1-xml",
        "p": 1
    }
    if type_param == "vod": params["category"] = "*"
    else: params["genre"] = "*"

    res = portal.make_request_with_retries(url, params=params, headers=portal.generate_headers(include_auth=True))
    data = portal.safe_json_parse(res)
    items = data.get("js", {}).get("data", [])
    print(f"Native {type_param} fav search returned: {len(items)} items")

try_fav("vod")
try_fav("itv")
