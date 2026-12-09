#!/usr/bin/env bash
# Prepare pinned upstream source in an external staging directory. Only build metadata
# is adapted for our AGP version; a narrow OkHttp API compatibility patch is applied.
set -euo pipefail
if [[ $# != 1 ]]; then
    echo "Usage: $0 /absolute/path/to/new-engine-directory" >&2
    exit 2
fi
dest=$(realpath -m "$1")
[[ ! -e "$dest" ]] || { echo "Destination already exists: $dest" >&2; exit 2; }
mkdir -p "$(dirname "$dest")"
tmp=$(mktemp -d "$(dirname "$dest")/.smarttube.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fetch_source() {
    local name="$1" rev="$2"
    git init -q "$tmp/$name"
    git -C "$tmp/$name" fetch --depth=1 "https://github.com/yuliskov/$name.git" "$rev"
    [[ "$(git -C "$tmp/$name" rev-parse FETCH_HEAD)" == "$rev" ]]
    git -C "$tmp/$name" checkout --detach -q "$rev"
}
# Both pins come from SmartTube af4895196189ebe9e5f32c4a7ee27a51f2e29d58.
fetch_source MediaServiceCore 42384aa92f8a4ba9051e36ac9fd2fbe520710721
fetch_source SharedModules 3ba376dd50714984705314680d9a28a24c06a96d
python3 - "$tmp" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
for repo, modules in [
    ("MediaServiceCore", ["youtubeapi", "mediaserviceinterfaces"]),
    ("SharedModules", ["sharedutils", "sharedtests", "commons-io-2.8.0", "j2v8"]),
]:
    for module in modules:
        path = root / repo / module
        manifest = path / "src/main/AndroidManifest.xml"
        source = manifest.read_text()
        match = re.search(r'\bpackage\s*=\s*"([^"]+)"', source)
        if not match:
            raise SystemExit(f"Missing upstream namespace: {manifest}")
        manifest.write_text(source[:match.start()] + source[match.end():])
        build = path / "build.gradle"
        gradle = build.read_text()
        if "android {" not in gradle:
            raise SystemExit(f"Unexpected upstream build: {build}")
        gradle = gradle.replace("android {", "android {\n    namespace '" + match[1] + "'\n    buildFeatures { buildConfig true }", 1)
        if "apply plugin: 'kotlin-android'" in gradle:
            gradle += "\nandroid { kotlinOptions { jvmTarget = '1.8' } }\n"
        build.write_text(gradle)
constants = root / "SharedModules/constants.gradle"
text = constants.read_text()
text = text.replace("compileSdkVersion = 34", "compileSdkVersion = 36")
text = text.replace("buildToolsVersion = '30.0.3'", "buildToolsVersion = '36.0.0'")
constants.write_text(text)
(root / "prepared.txt").write_text("MediaServiceCore 42384aa92f8a4ba9051e36ac9fd2fbe520710721\nSharedModules 3ba376dd50714984705314680d9a28a24c06a96d\n")
PY
python3 "$(dirname "${BASH_SOURCE[0]}")/patch-smarttube-engine.py" "$tmp"
mv "$tmp" "$dest"
trap - EXIT
printf 'Prepared engine: %s\n' "$dest"
