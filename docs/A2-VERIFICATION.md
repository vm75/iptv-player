# A2 server foundation — verification

Base: `04d2894c7ed85ac7efccd8a8749fa4ba2cf94812` (accepted A0/A1).
A2 awaits acceptance. No changes to Python reference implementation, Android
TV or GTK. This branch introduces a separate Axum/Tokio composition root.

## Configuration and operation

The server uses explicit administrator-provisioned bearer tokens:
one unique client ID and 256-bit random token per account/profile grant. Two
clients may share a profile deliberately; other clients cannot select it by
passing its ID. Account aliases are configured separately from the existing
canonical SQLite account key. The server owns the portal settings and reuses
the existing provider and serialized database workers. There is one worker per
configured account; concurrent provider operations for an account receive 429.

Create a private directory (mode 0700), copy an **authorized** portal's
plaintext settings into it (not a keyring reference), and restrict both the
settings and server JSON to mode 0600. Use a copied legacy database, not the
original desktop database. Stop writers before backing up; keep the entire
database and any associated SQLite WAL/SHM files together. Use a fresh database
path for a fresh install. The existing migrations run during startup.

Example server configuration (replace the placeholder with output of
`openssl rand -hex 32`; never commit real tokens or settings):

```json
{
  "listen": "127.0.0.1:8080",
  "database": "library.sqlite",
  "accounts": [
    {"id": "home", "label": "Home", "settings": "portal.json"}
  ],
  "clients": [
    {"id": "tv", "token": "REPLACE_WITH_64_HEX_CHARACTERS", "account": "home",
     "profile": "Default"}
  ]
}
```

Optional `profile_id` must identify an existing profile in that account.
Relative paths resolve against the server configuration directory. The server
only binds loopback; for remote use configure an authenticated TLS reverse
proxy. No media proxy is provided. Browser WebSocket origins are rejected;
native connections use an Authorization header. Browser/TV data integration
is deferred, not simulated.

```sh
cargo run --locked -p iptv-server -- /path/to/server.json
curl http://127.0.0.1:8080/api/v1/health
```

All routes except health require `Authorization: Bearer TOKEN`. Each token is
bound to a single client, account and profile. The administrator manages
credentials, account and profile provisioning by editing the private config
and restarting. No client can modify server-side credentials. Existing profile
IDs may be reused across restarts and migrations.

| Method | Route (prefix /api/v1) | Purpose |
| --- | --- | --- |
| GET | /health, /capabilities | Readiness and implemented features |
| GET | /portals, /profiles | Authorized account and profile |
| GET/POST | /portals/{id}/connection | Status/connect |
| GET | /categories?kind=movie | Cached categories |
| POST | /catalog/refresh | JSON kind and optional category |
| GET | /catalog?kind=movie&limit=50 | Scoped cached rows; category, q, offset optional |
| GET | /search?q=title | Global visible search |
| GET | /details?kind=movie&id=ID | Sanitized title details |
| GET | /epg?id=ID | Channel guide; force=true optional |
| GET/POST | /series | Cached hierarchy by id / refresh JSON id |
| GET/PUT | /watch | Entry by kind and id / movie mark JSON kind, id, watched |
| GET/PUT | /favorites | Read / set local favorite (kind, id, value) |
| GET/POST | /portal-favorites | Read / refresh JSON kind; optional toggle explicitly changes portal account favorites |
| GET | /history | Recent viewing history |
| POST | /playback | JSON kind, id; series also requires season, episode |
| GET/PUT/DELETE | /playback/{id} | Read lease / checkpoint JSON position, duration, played, finished / close |
| GET (upgrade) | /events | Native authenticated WebSocket invalidations |

Playback returns a signed URL, media user agent, numeric lease ID, resume
position and lease duration. These responses are not cacheable. Only the
owning client can checkpoint or close a lease. Use seconds, and send a
checkpoint at least every 30 seconds even when paused; `played` is cumulative
actual playing time. One lease per client and at most one lease per portal account, with a 120-second inactivity timeout. This conservative account limit avoids assuming multi-stream entitlement. An optional unique Idempotency-Key header on POST /playback allows a retry of the same request to recover its active lease without resolving another stream. Close a lease on stop; shutdown also releases active links using
the resolving portal. Clients never receive API cookies, credentials, or raw
catalog JSON. Signed media URLs are sensitive: do not log or store them.
Provider release is best effort, as in the shared core. A hard kill cannot
guarantee release; restart never restores an in-memory lease.

Events contain account alias, optional profile ID, topic and process-local
revision; after disconnect or a resync message refetch snapshots. Connection
status indicates last successful connection, not a continuous health check.
Account-wide portal favorites changes affect all profiles on that account;
local favorites do not.

## Verification

Run from the repository root:

```sh
cargo test --locked -p iptv-server -p iptv-core -p iptv-library -p iptv-providers
uv sync --locked
uv run --no-sync python -m unittest discover -s tests -q
cargo build --locked -p iptv-providers --example a2_protocol_probe
uv run --no-sync python tests/protocol_differential.py
cargo build --locked -p iptv-server
python3 tests/a2_server_integration.py
```

The server suite covers account/profile isolation, cache restart, raw provider
data redaction, actual HTTP provider requests, playback link resolution,
checkpoint/resume/close, client ownership, and authenticated WebSocket
delivery and reconnect. The differential suite runs both actual provider
implementations against the same synthetic responses. Request sequence,
method, path, decoded query fields and selected headers are compared;
timestamps, random tokens and JSON formatting are normalized. Query key order is also checked in the covered operations. The standalone integration runs the manual smoke script against a real server process and synthetic Generic and MAG520 portals, including media reads and MAG520 signed-link cleanup. Byte-identical HTTP encoding, all optional provider operations and live portal compatibility are not proven.

## Manual acceptance on an authorized portal

Use the private configuration above. In one terminal start the server:

```sh
cargo run --locked -p iptv-server -- /path/to/server.json
```

In a second terminal, set the six category/title environment variables
described in [M6 verification](M6-VERIFICATION.md#authorized-portal), then run:

```sh
python3 tests/a2_server_smoke.py /path/to/server.json tv --media
```

This calls the real server API, refreshes live/movie/series catalogs, fetches
details and EPG, checks series hierarchy, resolves and releases live/movie/
episode links, reads a small media sample, and refreshes portal favorites
without toggling them. Omit `--media` for a catalog and link-only check. Use
`IPTV_M6_SKIP_LIVE_MEDIA=1` only to skip live link resolution. Run for each
available Generic MAG250 and MAG520 configuration. A catalog-only pass is
not playback acceptance. Use authorized accounts only, and keep credentials
and signed URLs out of verification logs.

For manual isolation, use two client grants for the same account with distinct
profiles and a third grant for another account. Compare catalog, local
favorites, resume/history and event delivery. Restart the server and confirm
the database state is retained. Confirm a wrong token returns 401, a different
account connection returns 403, and another client's lease returns 404.

## Remaining gates and scope

CI must pass for the final implementation commit. Authorized live playback
and manual isolation checks remain user-run. The existing provider
regression suite covers additional M6 scenarios (transient failure,
pagination, favorites and release). Differential parity is a normalized
protocol comparison, not full byte-for-byte proof. Pairing and credential
rotation UI, dynamic multi-account/profile selection, downloads/recordings,
catch-up, collections, full episode watch editing and Android TV integration
remain later-phase work; administrative provisioning is sufficient for the
standalone A2 verification. Do not start A3 until A2 is accepted.

## Validation record (December 8, 2026)

Implementation tested at `2111aa72c0af3efdc534824bffb568fde4b9e60c`.

| Check | Result |
| --- | --- |
| A2 Rust regression and server tests | 55 passed. One opt-in transfer test skipped. |
| Full Rust workspace | 57 passed. Three opt-in tests skipped. |
| Python regression | 31 passed. |
| Python/Rust protocol differential | Generic MAG250 and MAG520 fixtures passed, including query-key order. |
| Standalone server integration | Both synthetic portals passed catalog and metadata checks and live, movie and episode media reads. MAG520 signed-link cleanup passed. |
| Playback lease follow-up | A separate Generic fixture check confirmed that a matching idempotent retry returned the same lease, a changed selection returned 409, and a second client on the account received 429 until the lease closed. |
| GitHub Actions | All four A2 test steps passed. [A2 server run 48171633053](https://github.com/vm75/iptv-player/actions/runs/48171633053). |
| Authorized live portal and manual isolation | Pending. No authorized portal configuration or selected media IDs were supplied for this run. |

A2 remains open pending authorized live-portal verification.
