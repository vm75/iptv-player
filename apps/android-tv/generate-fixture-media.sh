#!/usr/bin/env bash
set -euo pipefail
output=${1:?Pass an output directory}
mkdir -p "$output"
cd "$output"

# Synthetic 1080p motion and two distinguishable test tones.
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i 'testsrc2=size=1920x1080:rate=24' \
  -f lavfi -i 'sine=frequency=440:sample_rate=48000' \
  -f lavfi -i 'sine=frequency=660:sample_rate=48000' \
  -t 36 -map 0:v -map 1:a -map 2:a -metadata:s:a:0 language=eng -metadata:s:a:1 language=spa \
  -c:v libx264 -threads 2 -preset veryfast -crf 34 -profile:v high -pix_fmt yuv420p -g 48 -sc_threshold 0 \
  -c:a aac -b:a 64k -movflags +faststart sample.mp4
ffmpeg -hide_banner -loglevel error -y -i sample.mp4 -map 0:v -map 0:a:0 -t 12 -c copy sample.ts
ffmpeg -hide_banner -loglevel error -y -i sample.mp4 -map 0:v -map 0:a:0 -c copy \
  -hls_time 6 -hls_playlist_type vod -hls_segment_filename 'sample-%02d.ts' sample.m3u8
# SDR Main 10 HEVC on a simpler pattern for 4K decoder qualification.
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i 'smptehdbars=size=3840x2160:rate=24' -i sample.mp4 \
  -map 0:v -map 1:a -t 36 -pix_fmt yuv420p10le -c:v libx265 -preset ultrafast -crf 30 \
  -x265-params 'pools=2:frame-threads=2:log-level=error' -tag:v hvc1 -c:a copy \
  -movflags +faststart sample-4k.mp4
cat > en.vtt <<'VTT'
WEBVTT

00:00:02.000 --> 00:00:07.000
English · Synthetic playback fixture

00:00:12.000 --> 00:00:25.000
English · Check seeking and fullscreen captions
VTT
cat > es.vtt <<'VTT'
WEBVTT

00:00:02.000 --> 00:00:07.000
Español · Video de prueba

00:00:12.000 --> 00:00:25.000
Español · Prueba de subtítulos
VTT
