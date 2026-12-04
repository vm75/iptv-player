# M7.1 screenshot review

The approved mock PNGs remain the reference; these fixtures use synthetic artwork and
data, never real credentials or a network connection. The opt-in fixture exercises
the production Slint components, not a separate mock UI.

Run on Linux from the repository root:

```sh
cargo build --locked -p iptv-desktop-slint
xvfb-run -a -s '-screen 0 2560x1440x24' bash scripts/capture-m7-visual.sh
```

The script uses Xvfb, xauth, xdotool and ImageMagick. Results are written to
`target/m7-visual/`. On GitHub, see the Slint visual CI workflow and download
the screenshot artifact. The fixture covers Home (including a landscape and
missing image), empty Home, Live TV, Movies and TV Series at five logical sizes.
It uses software rendering at 1×; actual WSLg scaling, EGL video and real portal
data require separate local acceptance. A screenshot artifact or passing build
does not itself establish mock fidelity.

M7.1 remains open until a human review of the rendered screens and actual portal
behavior confirms the approved design. The remaining storyboard screens also
require separate visual verification.
