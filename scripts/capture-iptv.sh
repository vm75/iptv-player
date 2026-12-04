#!/usr/bin/env bash
# Non-root Android IPTV capture and offline Stalker protocol analysis.
set -Eeuo pipefail
umask 077
export LC_ALL=C

usage() {
  cat <<'EOF'
Usage: ./scripts/capture-iptv.sh ottnav|stbemu [options]
  --serial SERIAL       ADB device serial or connected IP:port
  --connect IP:PORT     Connect to an already paired/enabled ADB endpoint
  --package PACKAGE     Select an installed variant of the requested app
  --output DIR          Capture root (default: $PWD/captures); runs in DIR/<target>/
  --http-port PORT      Force HTTP dissection on an additional TCP port (repeatable)
  --full                Also export verbose packets and all HTTP objects (large)
  --max-stream-mib N    Skip portal TCP streams exceeding N MiB (default 8; 0 disables follows)
  --analyze-only PCAP   Copy an existing capture into a new run and analyze it; no ADB
  --help                Show help
Environment: PCAPDROID_API_KEY (optional, configured in PCAPdroid), ANDROID_SERIAL
Capture uses PCAPdroid VPN mode via ADB, never root or device tcpdump.
EOF
}
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
note() { printf '[%s] %s\n' "$(date +%H:%M:%S)" "$*"; }
[[ $# -gt 0 ]] || { usage; exit 2; }
case "$1" in
  ottnav|ottnavigator) target=ottnav; candidates=(studio.scillarium.ottnavigator);;
  stbemu) target=stbemu; candidates=(com.mvas.stb.emu.free com.mvas.stb.emu.pro);;
  -h|--help) usage; exit 0;;
  *) usage; exit 2;;
esac
shift
serial=${ANDROID_SERIAL:-}; connect=''; package=''; output="$PWD/captures"
full=0; max_mib=8; source_pcap=''; decode=()
while (($#)); do
  case "$1" in
    --serial|--connect|--package|--output|--http-port|--max-stream-mib|--analyze-only)
      [[ $# -ge 2 && -n "$2" ]] || die "Missing value for $1"
      case "$1" in
        --serial) serial=$2;; --connect) connect=$2;; --package) package=$2;;
        --output) output=$2;; --analyze-only) source_pcap=$2;;
        --max-stream-mib) max_mib=$2;;
        --http-port) [[ $2 =~ ^[0-9]{1,5}$ ]] && ((10#$2>=1 && 10#$2<=65535)) || die 'Invalid HTTP port'; decode+=(-d "tcp.port==$((10#$2)),http");;
      esac; shift 2;;
    --full) full=1; shift;; -h|--help) usage; exit 0;; *) die "Unknown option: $1";;
  esac
done
[[ $max_mib =~ ^(0|[1-9][0-9]{0,4})$ ]] || die 'Invalid --max-stream-mib'
[[ -z $package || $package =~ ^[A-Za-z0-9_]+(\.[A-Za-z0-9_]+)+$ ]] || die 'Invalid package name'
if [[ -n $package ]]; then
  match=0; for p in "${candidates[@]}"; do [[ $p != "$package" ]] || match=1; done
  ((match)) || die '--package must be an installed variant of the selected target'
fi

required=(tshark capinfos python3 awk sort uniq grep date mktemp cp mkdir chmod cat sleep tr)
[[ -n $source_pcap ]] || required+=(adb)
missing=(); for c in "${required[@]}"; do command -v "$c" >/dev/null || missing+=("$c"); done
if ((${#missing[@]})); then
  printf 'Missing commands: %s\n' "${missing[*]}" >&2
  cat >&2 <<'EOF'
Install dependencies, then rerun (do not run the capture script with sudo):
  Debian/Ubuntu: sudo apt update && sudo apt install adb tshark wireshark-common python3 gawk coreutils grep
  Arch Linux:    sudo pacman -Syu --needed android-tools wireshark-cli python gawk coreutils grep
EOF
  exit 1
fi
[[ -z $source_pcap || -f $source_pcap ]] || die 'Input PCAP not found'

pair_help() {
  cat >&2 <<'EOF'
On Android TV, enable Developer options and Wireless debugging.
For TVs with pairing-code support (typically Android TV 13+):
  1. Choose Pair device with pairing code on the TV.
  2. Run: adb pair TV_IP:PAIRING_PORT
     Enter the code displayed on the TV.
  3. On the main Wireless debugging screen, find the connection port.
     Run: adb connect TV_IP:CONNECTION_PORT
     (This is usually different from the pairing port.)
  4. Run: adb devices -l
For older TVs, enable vendor Network/ADB debugging if available and use
  adb connect TV_IP:5555
only if the TV exposes that port. Otherwise authorize USB debugging first;
  adb tcpip 5555; adb connect TV_IP:5555
may work on supported devices. Accept the device's authorization prompt.
Use a trusted local network and disable wireless debugging afterward.
EOF
}
ADB=(); pcap_pkg=com.emanuelef.remote_capture
ctrl="$pcap_pkg/.activities.CaptureCtrl"
key_args=(); active=0; remote=''; run=''; capture=''
if [[ -z $source_pcap ]]; then
  [[ -t 0 ]] || die 'Live capture requires an interactive terminal'
  adb start-server >/dev/null
  if [[ -n $connect ]]; then adb connect "$connect" || { pair_help; exit 1; }; serial=${serial:-$connect}; fi
  if [[ -z $serial ]]; then
    mapfile -t devices < <(adb devices | awk '$2=="device" {print $1}')
    if ((${#devices[@]} != 1)); then
      adb devices -l >&2
      if ((${#devices[@]} > 1)); then die 'Multiple devices: specify --serial SERIAL'; fi
      pair_help; exit 1
    fi
    serial=${devices[0]}
  fi
  ADB=(adb -s "$serial")
  if [[ $("${ADB[@]}" get-state 2>/dev/null || true) != device ]] || ! "${ADB[@]}" shell true >/dev/null 2>&1; then
    adb devices -l >&2; pair_help; die 'Device is not connected and authorized'
  fi
  installed=$("${ADB[@]}" shell pm list packages | tr -d '\r')
  has_pkg() { grep -Fxq "package:$1" <<< "$installed"; }
  if ! has_pkg "$pcap_pkg"; then
    cat >&2 <<'EOF'
Install PCAPdroid (release build, version 1.8.6 or newer recommended):
  https://github.com/emanuele-f/PCAPdroid/releases
  adb -s SERIAL install /path/to/PCAPdroid.apk
EOF
    die 'PCAPdroid is missing'
  fi
  version=$("${ADB[@]}" shell dumpsys package "$pcap_pkg" | awk '/versionCode=/ && !seen {sub(/.*versionCode=/, ""); sub(/ .*/, ""); print; seen=1}' | tr -d '\r')
  [[ $version =~ ^[0-9]+$ ]] && ((version >= 89)) || die 'Update PCAPdroid to a release with versionCode >= 89 (full_payload API)'
  if [[ -z $package ]]; then
    available=(); for p in "${candidates[@]}"; do if has_pkg "$p"; then available+=("$p"); fi; done
    ((${#available[@]})) || die 'Target app is not installed'
    if ((${#available[@]} > 1)); then printf 'Installed variants: %s\n' "${available[*]}" >&2; die 'Select one with --package'; fi
    package=${available[0]}
  fi
  has_pkg "$package" || die "Not installed: $package"
  # Restrict key characters to prevent remote-shell metacharacter interpretation.
  if [[ -n ${PCAPDROID_API_KEY:-} ]]; then
    [[ $PCAPDROID_API_KEY =~ ^[A-Za-z0-9_+=/-]+$ ]] || die 'Unsupported characters in PCAPDROID_API_KEY'
    key_args=(--es api_key "$PCAPDROID_API_KEY")
  fi
fi
mkdir -p -- "$output/$target"
run=$(mktemp -d -- "$output/$target/$(date +%Y%m%d_%H%M%S)_XXXXXX")
chmod 700 "$run"
capture="$run/${target}_baseline.pcap"
errors="$run/analysis_errors.log"
: > "$errors"
printf 'target=%s\npackage=%s\nserial=%s\nstarted=%s\n' "$target" "$package" "$serial" "$(date -Is)" > "$run/run_info.txt"
note "Run directory: $run"

# am start reports activity launch, not API completion. Check the service separately.
service_running() {
  local result
  result=$("${ADB[@]}" shell dumpsys activity services "$pcap_pkg" 2>>"$errors") || return 2
  if grep -Eq 'ServiceRecord\{.*com\.emanuelef\.remote_capture/[^ ]*CaptureService' <<< "$result"; then return 0; fi
  return 1
}
wait_service() {
  local want=$1 i rc
  for ((i=0; i<60; i++)); do
    if service_running; then rc=0; else rc=$?; fi
    [[ $rc == "$want" ]] && return 0
    sleep 1
  done
  return 1
}
control() {
  local action=$1; shift
  "${ADB[@]}" shell am start -W -n "$ctrl" --es action "$action" "${key_args[@]}" "$@"
}
stop_capture() {
  note 'Stopping capture via ADB; approve a stop consent dialog if shown on TV.'
  control stop >>"$run/adb_capture.log" 2>&1 || return 1
  wait_service 1 || return 1
  active=0
  return 0
}
cleanup() {
  local rc=$?
  trap - EXIT INT TERM
  if ((active)); then
    "${ADB[@]}" shell am force-stop "$package" >/dev/null 2>&1 || true
    if ! stop_capture; then printf 'Capture stop could not be verified. Stop PCAPdroid via ADB after reconnecting.\n' >&2; fi
    printf 'Interrupted run; recover device file %s if needed. Output: %s\n' "$remote" "$run" >&2
  fi
  exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [[ -n $source_pcap ]]; then
  cp -- "$source_pcap" "$capture"
else
  if service_running; then die 'A PCAPdroid capture/service already exists; stop it before starting a new run'; else rc=$?; [[ $rc == 1 ]] || die 'Cannot inspect PCAPdroid service'; fi
  note 'Stopping IPTV apps (without clearing their data)'
  for p in studio.scillarium.ottnavigator com.mvas.stb.emu.free com.mvas.stb.emu.pro; do
    if has_pkg "$p"; then "${ADB[@]}" shell am force-stop "$p"; fi
  done
  filename="${target}_$(date +%Y%m%d_%H%M%S)_${run##*_}.pcap"
  remote="/sdcard/Download/PCAPdroid/$filename"
  note 'Starting non-root, app-filtered PCAPdroid capture via ADB.'
  printf 'On the TV, approve the PCAPdroid control/VPN permission if prompted.\n'
  active=1
  control start --es pcap_dump_mode pcap_file --es pcap_name "$filename" \
    --es app_filter "$package" --ez root_capture false --ez tls_decryption false \
    --ez pcapng_format false --ez full_payload true --ez socks5_enabled false \
    --es ip_mode both --es block_quic never --ei snaplen 0 --ei max_pkts_per_flow 0 \
    --ei max_dump_size 0 >"$run/adb_capture.log" 2>&1 || die 'ADB start command failed; see adb_capture.log'
  wait_service 0 || die 'Capture service did not start; check TV permissions and adb_capture.log'
  # The named PCAP must exist before the target is launched.
  ready=0
  for ((i=0; i<30; i++)); do
    if "${ADB[@]}" shell test -f "$remote"; then ready=1; break; fi
    sleep 1
  done
  ((ready)) || die "Cannot find named capture at $remote; check Android storage permissions"
  note "Launching $package"
  launched=0
  for category in android.intent.category.LEANBACK_LAUNCHER android.intent.category.LAUNCHER; do
    component=$("${ADB[@]}" shell cmd package resolve-activity --brief -a android.intent.action.MAIN -c "$category" "$package" 2>/dev/null | tr -d '\r' | awk '/^[A-Za-z0-9_.]+\/[A-Za-z0-9_.$]+$/ {v=$0} END {print v}' || true)
    if [[ -n $component ]]; then
      if "${ADB[@]}" shell am start -W -a android.intent.action.MAIN -c "$category" -n "$component" >"$run/adb_launch.log" 2>&1 && ! grep -Eiq 'Error:|Exception|Status: timeout' "$run/adb_launch.log"; then launched=1; break; fi
    fi
  done
  if ((!launched)); then
    "${ADB[@]}" shell monkey -p "$package" -c android.intent.category.LAUNCHER 1 >"$run/adb_launch.log" 2>&1 || die 'Unable to launch app; see adb_launch.log'
    grep -Eq 'Events injected: 1' "$run/adb_launch.log" || die 'Unable to launch app; see adb_launch.log'
  fi
  cat <<'EOF'

ON THE ANDROID TV (use your authorized test provider):
  1. Connect/reload provider or refresh the portal; wait for initialization.
  2. Browse live categories and channels; open EPG for a channel.
  3. Play a live channel for 5–10 seconds; switch and play another briefly.
  4. Browse VOD categories, movie info and play a movie briefly.
  5. Browse series, seasons and episodes; play one episode briefly.
  6. Stop playback. Keep the app open until the script stops it.
Do not clear app data; use refresh if listings are cached. Keep playback short.
Only capture your own authorized traffic. Raw files may contain credentials.
EOF
  read -r -p 'Press Enter when the TV sequence is complete: ' reply
  if ! service_running; then note 'WARNING: capture service is no longer active; PCAP may be incomplete.'; fi
  note 'Stopping target app'
  "${ADB[@]}" shell am force-stop "$package"
  stop_capture || die 'Could not verify capture stopped; do not pull a live file'
  # Allow file close/scoped-storage bookkeeping before pulling.
  sleep 2
  note 'Fetching PCAP from Android TV'
  "${ADB[@]}" pull "$remote" "$capture" || die "Pull failed; device file retained: $remote"
  printf 'remote_pcap=%s\n' "$remote" >> "$run/run_info.txt"
fi
[[ -s $capture ]] || die 'PCAP is missing or empty'
capinfos "$capture" > "$run/capinfos.txt" 2>>"$errors" || die 'Invalid/unreadable PCAP; retained for inspection'
# Validate that at least one frame is readable (a PCAP header alone is insufficient).
first=$(tshark -n -r "$capture" -c 1 -T fields -e frame.number 2>>"$errors") || die 'Tshark could not read capture'
[[ -n $first ]] || die 'Capture has zero packets; check app filter and TV permissions'

TS=(tshark -n --disable-protocol json -r "$capture" "${decode[@]}")
failed=0
report() {
  local name=$1; shift
  note "Analyzing: $name"
  if ! "${TS[@]}" "$@" > "$run/$name" 2>>"$errors"; then
    printf 'FAILED: %s\n' "$name" >> "$errors"; failed=1
  fi
}
fields() {
  local name=$1 filter=$2; shift 2
  local args=() field
  for field in "$@"; do args+=(-e "$field"); done
  report "$name" -Y "$filter" -T fields -E header=y -E separator=/t -E quote=d -E occurrence=a '-E' 'aggregator=|' "${args[@]}"
}
report connections.txt -q -z conv,tcp -z conv,udp -z endpoints,ip -z endpoints,ipv6
report protocols.txt -q -z io,phs -z io,stat,1
fields dns.tsv dns frame.number frame.time_relative dns.qry.name dns.a dns.aaaa
fields tls.tsv 'tls.handshake.type == 1' frame.number frame.time_relative tcp.stream ip.dst ipv6.dst tls.handshake.extensions_server_name
fields http_requests.tsv 'http.request' frame.number frame.time_relative tcp.stream http.request.method http.host http.request.uri http.request.full_uri http.user_agent http.cookie http.authorization http.content_type http.request.line http.file_data
fields http_responses.tsv 'http.response' frame.number frame.time_relative tcp.stream http.request_in http.response.code http.content_type http.content_length http.location http.set_cookie
# A compact pass counts payload bytes per stream without writing per-packet data to disk.
note 'Measuring TCP stream sizes'
if ! "${TS[@]}" -Y tcp -T fields -e tcp.stream -e tcp.len 2>>"$errors" | awk -F '\t' '$1 ~ /^[0-9]+$/ {n[$1]+=$2} END {for (s in n) print s "\t" n[s]}' | sort -n > "$run/tcp_stream_sizes.tsv"; then failed=1; fi

note 'Extracting Stalker request sequence and protocol parameters'
python3 - "$run" <<'PY'
import csv, json, re, sys
from collections import Counter, defaultdict
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit, unquote

root = Path(sys.argv[1]); csv.field_size_limit(sys.maxsize)

def rows(name):
    with (root / name).open(newline='', encoding='utf-8', errors='replace') as f:
        yield from csv.DictReader(f, delimiter='\t')

def body_text(value):
    value = value or ''
    if value and len(value.replace(':', '')) % 2 == 0 and re.fullmatch(r'[0-9a-fA-F:]+', value):
        try: return bytes.fromhex(value.replace(':', '')).decode('utf-8', 'replace')
        except ValueError: pass
    return value

def norm(k): return re.sub(r'[^a-z0-9]', '', k.lower())
keys = {norm(k): k for k in ('mac', 'device_id', 'device_id2', 'serial_number', 'sn', 'signature', 'stb_type', 'stb_lang', 'model', 'device_model', 'device_type', 'client_type', 'hw_version', 'hw_version_2', 'ver', 'version', 'firmware', 'image_version', 'image_description', 'api_signature', 'api_version', 'auth_second_step', 'not_valid_token', 'token', 'access_token', 'authorization', 'password', 'login', 'username', 'uid', 'timezone', 'time_zone', 'lang', 'language', 'metrics', 'random', 'prehash', 'JsHttpRequest', 'X-User-Agent', 'User-Agent', 'Accept-Language', 'Referer', 'Origin', 'Cookie')}
secret = {norm(k) for k in ('token', 'access_token', 'authorization', 'password', 'login', 'username', 'signature', 'api_signature', 'random', 'prehash', 'cookie')}
observations = defaultdict(dict)

def record(k, v, frame, source, host):
    n = norm(k)
    if n not in keys or v is None or v == '': return
    if isinstance(v, (dict, list)):
        if n == 'metrics': walk(v, frame, source + '.metrics', host)
        return
    v = str(v)
    if n == 'metrics':
        try: walk(json.loads(v), frame, source + '.metrics', host)
        except (ValueError, TypeError): pass
        return
    if n in secret:
        v = ('Bearer [redacted]' if n == 'authorization' and v.lower().startswith('bearer ') else '[present; redacted]')
    # Avoid leaking userinfo, queries or stream credentials in referer/origin.
    if n in ('referer', 'origin'):
        try:
            u = urlsplit(v); v = f'{u.scheme}://{u.hostname or ""}{u.path}' if u.hostname else '[present]'
        except ValueError: v = '[present]'
    if len(v) > 4096: v = v[:4096] + ' [truncated]'
    bucket = observations[keys[n]]
    identity = (host, v)
    if identity not in bucket:
        bucket[identity] = {'value': v, 'host': host, 'first_frame': frame, 'sources': [], 'occurrences': 0}
    obs = bucket[identity]; obs['occurrences'] += 1
    if source not in obs['sources']: obs['sources'].append(source)

def walk(obj, frame, source, host):
    if isinstance(obj, dict):
        for k, v in obj.items():
            record(k, v, frame, source, host)
            if isinstance(v, (dict, list)) and norm(k) != 'metrics': walk(v, frame, source, host)
    elif isinstance(obj, list):
        for v in obj: walk(v, frame, source, host)

requests = []; hosts = set(); actions = Counter(); portal_streams = set(); portal_endpoints = set(); all_streams = set(); by_frame = {}; http_count=0
known_types = {'stb', 'itv', 'vod', 'series', 'radio', 'account_info', 'epg', 'tv', 'media', 'reminder', 'karaoke'}
known_actions = {'handshake', 'get_profile', 'get_main_info', 'get_genres', 'get_all_channels', 'get_ordered_list', 'get_epg_info', 'get_short_epg', 'create_link', 'get_categories', 'get_account_info', 'get_modules', 'get_localization', 'get_settings', 'get_events', 'get_ad', 'get_watchdog'}
for row in rows('http_requests.tsv'):
    http_count += 1
    get = lambda k: row.get(k) or ''
    frame, stream, host = get('frame.number'), get('tcp.stream'), get('http.host')
    if stream.isdigit(): all_streams.add(int(stream))
    uri = get('http.request.uri') or get('http.request.full_uri')
    try: parsed = urlsplit(uri); query = parse_qsl(parsed.query, keep_blank_values=True)
    except ValueError: continue
    ctype = get('http.content_type').lower()
    body = body_text(get('http.file_data')); post = []; obj = None
    if 'application/x-www-form-urlencoded' in ctype:
        post = parse_qsl(body, keep_blank_values=True)
    elif 'json' in ctype or body.lstrip().startswith('{'):
        try:
            obj = json.loads(body)
            if isinstance(obj, dict): post = [(k, v) for k, v in obj.items() if isinstance(v, (str, int, float, bool))]
        except (ValueError, TypeError): pass
    params = dict(query + post)
    action = str(params.get('action', '')); kind = str(params.get('type', ''))
    path = parsed.path.lower()
    endpoint = path.endswith(('/portal.php', '/server/load.php', '/load.php')) or '/stalker_portal/' in path
    if not (endpoint or (action and (kind.lower() in known_types or action.lower() in known_actions or 'JsHttpRequest' in params))): continue
    # Keep all requests to recognizable portal endpoints, even without an action.
    hosts.add(host); portal_endpoints.add((host, parsed.path))
    if stream.isdigit(): portal_streams.add(int(stream))
    if action: actions[action] += 1
    requests.append([frame, get('frame.time_relative'), stream, host, get('http.request.method'), parsed.path, kind, action, uri])
    by_frame[frame] = {'host': host, 'action': action}
    for source, pairs in [('query', query), ('form', post)]:
        for k, v in pairs: record(k, v, frame, source, host)
    if isinstance(obj, dict): walk(obj, frame, 'request_json', host)
    for k, field in [('User-Agent','http.user_agent'), ('Authorization','http.authorization'), ('Cookie','http.cookie')]:
        record(k, get(field), frame, 'header', host)
    for part in get('http.cookie').split(';'):
        if '=' in part:
            k, v = part.strip().split('=', 1); record(k, unquote(v), frame, 'cookie', host)
    for line in get('http.request.line').split('|'):
        if ':' in line:
            k, v = line.split(':', 1); record(k.strip(), v.strip().removesuffix(r'\r\n').strip(), frame, 'header', host)

with (root / 'stalker_requests.tsv').open('w', newline='') as f:
    w = csv.writer(f, delimiter='\t'); w.writerow(['frame','time_relative','tcp_stream','host','method','path','type','action','uri']); w.writerows(requests)
(root / 'actions.txt').write_text(''.join(r[7]+'\n' for r in requests if r[7]))
(root / 'action_counts.txt').write_text(''.join(f'{n:8d} {a}\n' for a,n in actions.most_common()))
for name, values in [('http_stream_ids.txt', all_streams), ('stalker_stream_ids.txt', portal_streams)]:
    (root / name).write_text(''.join(f'{s}\n' for s in sorted(values)))

# Link responses to the request frames and select small authentication/profile bodies.
response_frames = set(); response_count=0
with (root / 'stalker_responses.tsv').open('w', newline='') as f:
    w = csv.writer(f, delimiter='\t'); w.writerow(['frame','request_frame','host','action','code','content_type','content_length'])
    for row in rows('http_responses.tsv'):
        req = by_frame.get(row.get('http.request_in') or '')
        if not req: continue
        response_count += 1
        frame=row.get('frame.number') or ''; length=row.get('http.content_length') or ''
        w.writerow([frame,row.get('http.request_in'),req['host'],req['action'],row.get('http.response.code'),row.get('http.content_type'),length])
        if req['action'] in {'handshake','get_profile','get_main_info','get_account_info'} and frame.isdigit() and (not length.isdigit() or int(length)<=2*1024*1024):
            response_frames.add(int(frame))
        for part in (row.get('http.set_cookie') or '').split('|'):
            if '=' in part:
                k,v=part.split(';',1)[0].split('=',1); record(k.strip(),unquote(v),frame,'set_cookie',req['host'])

(root / 'profile_response_frames.txt').write_text(''.join(f'{s}\n' for s in sorted(response_frames)))
(root / 'request_index.json').write_text(json.dumps(by_frame, indent=2)+'\n')
# Serialize a temporary state for the second extraction step; the finished JSON is self-contained.
summary = {'http_requests_seen': http_count, 'stalker_requests_seen': len(requests), 'stalker_responses_seen': response_count, 'profile_json_responses_decoded': 0, 'portal_hosts': sorted(hosts), 'portal_endpoints': [{'host':h,'path':p} for h,p in sorted(portal_endpoints)], 'action_counts': dict(actions), 'observed_parameters': {k:list(v.values()) for k,v in sorted(observations.items())}, 'notes': ['Only observed plaintext HTTP fields are reported; absent fields are not inferred.', 'Credentials and authentication values are redacted in this summary only. Raw capture and TSV files may contain secrets.', 'MAC, device identifiers and serials remain visible; treat the whole run as private.', 'Portal detection is heuristic and may miss nonstandard API requests.']}
(root / 'protocol_params.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False)+'\n')
PY

# Retrieve only selected response bodies, avoiding large channel lists/video objects.
mapfile -t frames < "$run/profile_response_frames.txt"
if ((${#frames[@]})); then
  : > "$run/profile_response_bodies.tsv"
  # Chunk display filters to avoid OS argument length limits.
  for ((offset=0; offset<${#frames[@]}; offset+=200)); do
    chunk=("${frames[@]:offset:200}"); joined="${chunk[*]}"
    if ! "${TS[@]}" -Y "frame.number in {$joined}" -T fields -E header=y -E separator=/t -E quote=d -E occurrence=f \
      -e frame.number -e http.request_in -e http.file_data >> "$run/profile_response_bodies.tsv" 2>>"$errors"; then failed=1; fi
  done
  python3 - "$run" <<'PY'
import csv, json, re, sys
from pathlib import Path
root=Path(sys.argv[1]); csv.field_size_limit(sys.maxsize)
summary=json.loads((root/'protocol_params.json').read_text()); index=json.loads((root/'request_index.json').read_text())
allowed={re.sub('[^a-z0-9]','',s.lower()):s for s in ['mac','device_id','device_id2','sn','serial_number','stb_type','model','device_model','hw_version','hw_version_2','ver','version','image_version','api_version','auth_second_step','not_valid_token','timezone','token','access_token','random','signature','api_signature','login','username','password']}
redact={'token','accesstoken','random','signature','apisignature','login','username','password'}
def walk(obj, frame, host):
    if isinstance(obj,dict):
        for k,v in obj.items():
            n=re.sub('[^a-z0-9]','',k.lower())
            if n in allowed and isinstance(v,(str,int,float,bool)) and v!='':
                val='[present; redacted]' if n in redact else str(v)[:4096]
                bucket=summary['observed_parameters'].setdefault(allowed[n],[])
                item=next((i for i in bucket if i['value']==val and i['host']==host),None)
                if item is None:
                    item={'value':val,'host':host,'first_frame':frame,'sources':[],'occurrences':0}; bucket.append(item)
                item['occurrences']+=1
                if 'response_json' not in item['sources']: item['sources'].append('response_json')
            if isinstance(v,(dict,list)): walk(v,frame,host)
    elif isinstance(obj,list):
        for v in obj: walk(v,frame,host)
count=0
with (root/'profile_response_bodies.tsv').open(newline='',encoding='utf-8',errors='replace') as f:
    for row in csv.DictReader(f,delimiter='\t'):
        req=index.get(row.get('http.request_in') or '')
        if not req: continue
        s=row.get('http.file_data') or ''
        if len(s)>6*1024*1024: continue
        if s and len(s.replace(':','')) % 2 == 0 and re.fullmatch(r'[0-9a-fA-F:]+',s):
            try: s=bytes.fromhex(s.replace(':','')).decode('utf-8','replace')
            except ValueError: continue
        try: obj=json.loads(s)
        except (ValueError,TypeError): continue
        walk(obj,row['frame.number'],req['host']); count+=1
summary['profile_json_responses_decoded']=count
(root/'protocol_params.json').write_text(json.dumps(summary,indent=2,ensure_ascii=False)+'\n')
PY
fi

# Follow only portal streams of a bounded size. Batch -z options to share PCAP reads.
mkdir -p "$run/stalker_streams"
awk -v limit="$((max_mib*1024*1024))" 'FILENAME==ARGV[1] {wanted[$1]=1; next} ($1 in wanted) {if(limit>0 && $2<=limit) print $1}' "$run/stalker_stream_ids.txt" "$run/tcp_stream_sizes.tsv" > "$run/followed_stream_ids.txt"
awk 'FILENAME==ARGV[1] {done[$1]=1; next} !($1 in done)' "$run/followed_stream_ids.txt" "$run/stalker_stream_ids.txt" > "$run/skipped_stream_ids.txt"
mapfile -t streams < "$run/followed_stream_ids.txt"
if ((${#streams[@]})); then
  note "Following ${#streams[@]} bounded portal streams in batches of 16"
  : > "$run/stalker_streams.txt"
  for ((offset=0; offset<${#streams[@]}; offset+=16)); do
    args=(); for stream in "${streams[@]:offset:16}"; do args+=(-z "follow,tcp,ascii,$stream"); done
    if ! "${TS[@]}" -q "${args[@]}" >> "$run/stalker_streams.txt" 2>>"$errors"; then failed=1; fi
  done
  # Split on actual follow-stream section headers; preserve the original combined report.
  python3 - "$run" <<'PY'
import re, sys
from pathlib import Path
root=Path(sys.argv[1]); out=None
with (root/'stalker_streams.txt').open(encoding='utf-8',errors='replace') as f:
    for line in f:
        m=re.fullmatch(r'Filter: tcp\.stream eq (\d+)\s*',line)
        if m:
            if out: out.close()
            out=(root/'stalker_streams'/f'stream_{m.group(1)}.txt').open('w')
            out.write('Follow: tcp,ascii\n')
        if out: out.write(line)
        if out and re.fullmatch(r'={20,}\s*',line): out.close(); out=None
if out: out.close()
PY
fi

if ((full)); then
  report packets.txt -V
  report http.txt -Y 'http.request || http.response' -V
  mkdir -p "$run/http_objects"
  report http_export.log -q --export-objects "http,$run/http_objects"
fi

python3 - "$run" <<'PY'
import json, sys
from pathlib import Path
p=Path(sys.argv[1]); s=json.loads((p/'protocol_params.json').read_text())
lines=[f"HTTP requests: {s['http_requests_seen']}", f"Stalker requests: {s['stalker_requests_seen']}", f"Stalker responses linked: {s['stalker_responses_seen']}", '', 'Portal endpoints:']
lines += [f"  {e['host']}{e['path']}" for e in s['portal_endpoints']]
lines += ['', 'Observed parameters (see JSON for host/frame/source):']
for key, values in s['observed_parameters'].items():
    for item in values: lines.append(f"  {key}: {item['value']}")
lines += ['', *s['notes']]
(p/'protocol_params.txt').write_text('\n'.join(lines)+'\n')
print('\n'.join(lines[:3]))
if not s['stalker_requests_seen']:
    print('WARNING: No recognizable plaintext Stalker requests. Check TLS, provider caching, or try --http-port.')
PY
printf 'finished=%s\nanalysis_failed=%s\n' "$(date -Is)" "$failed" >> "$run/run_info.txt"
note "Results: $run"
printf '  %s\n' "$capture" "$run/protocol_params.json" "$run/protocol_params.txt" "$run/stalker_requests.tsv" "$run/action_counts.txt"
if ((failed)); then die "One or more analysis commands failed; inspect $errors (capture retained)"; fi
note 'Complete. Keep this directory private; the original device capture is retained.'
