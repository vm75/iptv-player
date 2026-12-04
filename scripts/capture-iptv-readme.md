# IPTV packet capture and analysis

`capture-iptv.sh` captures and analyzes OTT Navigator or STBEmu traffic on a non-rooted Android TV. It uses ADB to control PCAPdroid's VPN capture API, then runs Tshark and extracts observed Stalker Portal protocol parameters. No `su`, `adb root`, device-side `tcpdump`, or manual PCAPdroid start/stop operation is required.

## 1. Workspace layout

Place these files in your repository:

```text
workspace-root/
├── scripts/
│   ├── capture-iptv.sh
│   └── capture-iptv-readme.md
└── captures/                         # generated, not committed
    ├── ottnav/
    │   └── YYYYMMDD_HHMMSS_XXXXXX/
    └── stbemu/
        └── YYYYMMDD_HHMMSS_XXXXXX/
```

Run commands in this guide **from the workspace root**:

```bash
chmod +x scripts/capture-iptv.sh
./scripts/capture-iptv.sh --help
```

The default capture root is `$PWD/captures`, where `$PWD` is the working directory when the script is invoked, not the location of the script. Each capture or offline analysis gets a fresh timestamped directory with a random suffix under its target. Existing runs are not overwritten. A failed run may leave partial output for troubleshooting.

Use `--output DIR` to override the capture root. Relative paths are resolved from the current working directory. The target and unique run subdirectories are still appended.

## 2. Prerequisites

The script checks host commands and prints installation instructions if any are missing. It does not install dependencies or require `sudo` itself.

### Debian / Ubuntu

```bash
sudo apt update
sudo apt install adb tshark wireshark-common python3 gawk coreutils grep
```

### Arch Linux

```bash
sudo pacman -Syu --needed android-tools wireshark-cli python gawk coreutils grep
```

Offline analysis does not require ADB or an Android device.

### Android TV

Install the selected IPTV application and [PCAPdroid](https://github.com/emanuele-f/PCAPdroid/releases). The script checks for PCAPdroid versionCode 89 or newer (full-payload API support; version 1.8.6 or newer recommended).

Package names:

| Application | Package |
| --- | --- |
| OTT Navigator | `studio.scillarium.ottnavigator` |
| STBEmu Free | `com.mvas.stb.emu.free` |
| STBEmu Pro | `com.mvas.stb.emu.pro` |
| PCAPdroid | `com.emanuelef.remote_capture` |

If PCAPdroid is missing, download an appropriate release APK and install it on the authorized TV:

```bash
adb install /path/to/PCAPdroid.apk
```

Android may prompt for initial VPN authorization, storage permissions, or PCAPdroid API control consent. Accept these on the TV when required. Start/stop requests are issued by ADB; there is no need to open PCAPdroid to manually start a capture. Another VPN or existing capture may prevent this workflow from running.

## 3. Pair and connect ADB

Enable Developer options and Wireless debugging on the TV. For devices supporting pairing codes, select **Pair device with pairing code**, then run:

```bash
adb pair TV_IP:PAIRING_PORT
adb connect TV_IP:CONNECTION_PORT
adb devices -l
```

Replace the placeholders with actual values shown on the TV. The pairing and connection ports are normally different. Enter the pairing code when prompted. A usable device must show `device`, not `offline` or `unauthorized`.

For older Android TV devices that support network debugging on port 5555, enable it and run `adb connect TV_IP:5555`. Some devices require authorized USB debugging and `adb tcpip 5555` first. Availability varies by device. Use a trusted network and disable wireless debugging when finished.

The script automatically selects a single authorized device. If none are available, it prints connection instructions. If multiple devices are present, specify `--serial SERIAL`.

## 4. Capture traffic

```bash
./scripts/capture-iptv.sh ottnav
./scripts/capture-iptv.sh stbemu
```

Run these separately, not concurrently. Select a specific STBEmu variant when both are installed:

```bash
./scripts/capture-iptv.sh stbemu --package com.mvas.stb.emu.pro
```

Connect to an already paired device or select a connected device:

```bash
./scripts/capture-iptv.sh ottnav --connect 192.168.1.100:5555
./scripts/capture-iptv.sh stbemu --serial 192.168.1.100:5555
```

The addresses above are examples; use the TV's actual address and port. `--connect` does not perform pairing.

### Optional PCAPdroid API key

Configure an API key once in PCAPdroid's control permissions settings (if supported by the installed version). To avoid saving the key in shell history:

```bash
read -rs -p 'PCAPdroid API key: ' PCAPDROID_API_KEY
export PCAPDROID_API_KEY
echo
./scripts/capture-iptv.sh ottnav
unset PCAPDROID_API_KEY
```

An API key can reduce control consent prompts, but Android VPN authorization may still be required. Do not share the key.

### Capture sequence

The script checks dependencies, connection, application packages, and whether a capture is already active. It then stops installed IPTV apps without clearing their data, starts an app-filtered non-root capture via ADB, waits for the named capture file, launches the requested app, and prints instructions for the TV.

Use the same authorized provider and comparable actions for both apps:

1. Refresh provider data and allow portal authentication/initialization to finish.
2. Browse live TV categories and channel listings; open EPG.
3. Play one live channel for 5–10 seconds, switch to another briefly.
4. Browse VOD categories and movie details; briefly play a movie.
5. Browse series, seasons and episodes; briefly play an episode.
6. Stop playback and press Enter in the host terminal.

The script stops the target app and capture, pulls the PCAP, validates it, and runs the analysis. Captures are also retained on the device under `/sdcard/Download/PCAPdroid/`. If interrupted, the script attempts to stop the capture gracefully. Check the device and recovery path printed in the terminal if cleanup fails.

## 5. Analyze existing PCAPs

Use the same pipeline without an Android TV:

```bash
./scripts/capture-iptv.sh ottnav --analyze-only captures.ottnav/ottnav_baseline.pcap
./scripts/capture-iptv.sh stbemu --analyze-only captures.stbemu/stbemu_baseline.pcap
```

The legacy paths above are examples for older captures. Supply any existing readable PCAP path, including one inside the new `captures/` directory. The original file is copied into a fresh target run directory and not modified.

## 6. Options

| Option | Purpose |
| --- | --- |
| `--serial SERIAL` | Select an authorized ADB device. Defaults to `ANDROID_SERIAL` or automatic selection. |
| `--connect IP:PORT` | Connect to an already paired/enabled ADB endpoint. |
| `--package PACKAGE` | Select an installed variant of the requested app. |
| `--output DIR` | Override the capture root (default `$PWD/captures`). |
| `--http-port PORT` | Force HTTP dissection on an additional TCP port; repeatable. |
| `--max-stream-mib N` | Skip portal streams exceeding N MiB of TCP payload (default 8); 0 disables reconstruction. |
| `--full` | Generate verbose packet reports and export HTTP objects; can be large. |
| `--analyze-only PCAP` | Copy and analyze a pre-existing capture without ADB. |
| `--help` | Display usage. |

Examples:

```bash
./scripts/capture-iptv.sh ottnav --max-stream-mib 0
./scripts/capture-iptv.sh stbemu --max-stream-mib 32
./scripts/capture-iptv.sh ottnav --http-port 8080 --full
./scripts/capture-iptv.sh ottnav --output /path/to/private/captures
```

## 7. Analysis output

Typical run directory: `captures/ottnav/20261204_023500_aB3dE7/`.

| File or directory | Contents |
| --- | --- |
| `<target>_baseline.pcap` | Original capture or copy of offline input. |
| `protocol_params.json` | Structured observed parameters, provenance, portal endpoints, action counts. |
| `protocol_params.txt` | Human-readable parameter summary. |
| `stalker_requests.tsv`, `stalker_responses.tsv` | Recognizable portal API requests and linked responses. |
| `actions.txt`, `action_counts.txt` | Ordered actions and frequency counts. |
| `http_requests.tsv`, `http_responses.tsv` | Plaintext HTTP metadata and request fields. |
| `connections.txt`, `protocols.txt` | TCP/UDP conversations, endpoints, protocol hierarchy and traffic statistics. |
| `dns.tsv`, `tls.tsv` | Observed DNS and TLS handshake metadata. |
| `tcp_stream_sizes.tsv` | TCP payload size estimates by stream. |
| `http_stream_ids.txt`, `stalker_stream_ids.txt` | HTTP and recognized portal stream IDs. |
| `followed_stream_ids.txt`, `skipped_stream_ids.txt` | Stream reconstruction decisions. |
| `stalker_streams/`, `stalker_streams.txt` | Individual and combined ASCII portal streams (when available). |
| `profile_response_frames.txt`, `request_index.json`, `profile_response_bodies.tsv` | Response linkage and selected authentication/profile bodies (where available). |
| `capinfos.txt`, `run_info.txt` | Capture metadata and run status. |
| `analysis_errors.log`, `adb_capture.log`, `adb_launch.log` | Diagnostics; ADB logs are live-capture only. |
| `packets.txt`, `http.txt`, `http_objects/`, `http_export.log` | Optional `--full` outputs. |

The parameter extractor looks for MAC, device ID, device ID 2, serial number, STB type, hardware/software version, API version, user agent, cookies, timezone, language, authentication-related fields, and nested device metrics. It reports only values observed in recognizable plaintext requests or selected responses. The summary redacts known credential and token fields, but device IDs and MACs remain visible.

### Comparing two runs

Substitute real run directory names:

```bash
OTT_RUN=captures/ottnav/OTT_RUN_DIRECTORY
STB_RUN=captures/stbemu/STB_RUN_DIRECTORY

diff -u "$STB_RUN/action_counts.txt" "$OTT_RUN/action_counts.txt"
diff -u "$STB_RUN/protocol_params.txt" "$OTT_RUN/protocol_params.txt"
```

A nonzero `diff` exit code can simply indicate that the files differ. Compare request order, endpoints, device identity fields and profile parameters using `stalker_requests.tsv` and `protocol_params.json`.

## 8. Performance and troubleshooting

- Keep playback short. Media payloads make PCAPs large and slow to analyze.
- Tshark disables name resolution and JSON dissection to avoid expensive processing. It follows only recognized portal streams, in batches of 16, with an 8 MiB per-stream threshold by default. Multiple analysis passes still read the PCAP.
- Use `--max-stream-mib 0` if stream reconstruction is slow. Avoid `--full` unless verbose dumps and extracted objects are needed.
- If the app does not launch or capture does not start, inspect ADB logs and permission prompts on the TV. If pulling fails, inspect the named file in `/sdcard/Download/PCAPdroid/` and the terminal recovery information.
- If no Stalker requests are detected, refresh provider data, check `tls.tsv` for HTTPS, or use `--http-port` for nonstandard plaintext HTTP ports.
- If analysis fails, inspect `analysis_errors.log` and `run_info.txt`; the PCAP is retained for offline analysis.

## 9. Limitations and data privacy

PCAPdroid's VPN capture is not physical-interface packet capture. TLS decryption is intentionally disabled; HTTPS payloads cannot be read by these reports. Cached data, incomplete captures, nonstandard portal APIs and Tshark dissection limitations can cause missing parameters. Portal detection and parameter extraction are heuristic, not proof that a parameter is required. The live ADB/PCAPdroid workflow needs validation on your own TV.

Capture only your own authorized traffic. Raw files, logs, URLs and HTTP bodies may contain credentials, session tokens, device identifiers and private provider information. The summary is not guaranteed to be fully anonymized. Keep every run private.

Add this to the workspace root `.gitignore` manually:

```gitignore
/captures/
/captures.ottnav/
/captures.stbemu/
```

The last two entries cover legacy capture directories. Do not commit captures or API keys. The script does not modify Git or upload any results.
