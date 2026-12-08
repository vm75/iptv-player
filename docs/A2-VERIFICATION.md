# A2 server foundation — work in progress

Base: `04d2894c7ed85ac7efccd8a8749fa4ba2cf94812` (accepted A0/A1).
A2 is **not accepted**. No changes to Python reference implementation, Android
TV or GTK. This branch introduces a separate Axum/Tokio composition root.

## Configuration and operation

The first implementation uses explicit administrator-provisioned bearer tokens:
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

All routes except health require `Authorization: Bearer TOKEN`. Implemented
route code: capabilities, portals, portal connection GET/POST, profiles,
cached categories, paged cached catalog, catalog refresh, watch GET/PUT
(movie mark/unmark), recent history, and WebSocket events. Catalog responses
omit raw provider JSON. Events contain an account alias, optional profile ID,
topic and process-local revision; after disconnect or a resync message refetch
snapshots. Connection status indicates last successful connection, not a
continuous portal health check. No client can modify server-side credentials.

## Verification

Run from the repository root:

```sh
cargo test --locked -p iptv-server -p iptv-core -p iptv-library -p iptv-providers
uv sync --locked
uv run --no-sync python -m unittest discover -s tests -q
cargo build --locked -p iptv-providers --example a2_protocol_probe
uv run --no-sync python tests/protocol_differential.py
```

The server test source exercises authorization, two account caches with the
same item ID, separate profiles within an account, database restart, redaction,
and the existing provider worker against a loopback synthetic portal.
The differential harness runs actual Python and Rust clients against identical
synthetic responses for Generic MAG250 (including handshake 404 fallback) and
MAG520 (shell, initialization, watchdog), and compares request order, method,
path, decoded query fields, selected headers and token replacement. Query-key
ordering differences are printed; metrics JSON formatting is normalized.
These are not full byte-level parity checks.

**Not yet verified:** build/test execution in this environment (no Cargo and no
direct clone/network), dependency lockfile regeneration, CI execution, broader
differential coverage (pagination, auth refresh, metadata, EPG, favorites,
series/files, catch-up and stream release), browser-origin policy, WebSocket
transport and reconnect tests, complete account/profile CRUD and selection,
credential rotation, playback/session cleanup and server-level M6 live tests.
No authorized live portal or production data was accessed. Do not advance to
A3 until the remaining A2 gates are met.
