#!/usr/bin/env bash
# Generates a synthetic test set in testdata/ that mimics the PRD's categories.
# Real footage predicts sizes better; drop real clips into testdata/real/ too.
set -euo pipefail
cd "$(dirname "$0")/../testdata"
enc=(-c:v hevc_videotoolbox -b:v 40M -tag:v hvc1)
aud=(-f lavfi -i "sine=frequency=440:sample_rate=48000")

mk() { [ -f "$1" ] && return; echo "making $1"; shift_out="$1"; shift; ffmpeg -v error -y "$@" "$shift_out"; }

# 4K handheld-like: busy pattern + temporal grain, 60 s
mk handheld_4k.mp4 -f lavfi -i "testsrc2=s=3840x2160:r=30,noise=alls=12:allf=t" "${aud[@]}" -t 60 "${enc[@]}" -c:a aac -shortest
# Talking head-like: mostly static frame with small motion, 1080p 45 s
mk talking_1080.mp4 -f lavfi -i "color=c=0x4a5a6a:s=1920x1080:r=30,drawbox=x='900+40*sin(t)':y=300:w=300:h=480:color=0xd8b89a:t=fill,noise=alls=3:allf=t" "${aud[@]}" -t 45 -c:v libx264 -crf 12 -preset veryfast -c:a aac -shortest
# Screen recording: static bars and a clock, 1440p 30 s
mk screen_1440.mp4 -f lavfi -i "smptehdbars=s=2560x1440:r=30,drawbox=x='mod(t*200,2400)':y=1200:w=160:h=60:color=white:t=fill" "${aud[@]}" -t 30 -c:v libx264 -crf 10 -preset veryfast -c:a aac -shortest
# Low-light phone: dark, heavy grain, 1080p 30 s
mk lowlight_1080.mp4 -f lavfi -i "testsrc2=s=1920x1080:r=30,eq=brightness=-0.35,noise=alls=30:allf=t" "${aud[@]}" -t 30 -c:v libx264 -crf 14 -preset veryfast -c:a aac -shortest
# Portrait phone clip: landscape coded, display rotation 90, 4K 20 s, 60 fps
if [ ! -f portrait_4k.mov ]; then
  ffmpeg -v error -y -f lavfi -i "testsrc2=s=3840x2160:r=60,noise=alls=8:allf=t" "${aud[@]}" -t 20 "${enc[@]}" -c:a aac -shortest _p.mov
  ffmpeg -v error -y -display_rotation 90 -i _p.mov -c copy -metadata creation_time=2025-06-01T12:00:00Z portrait_4k.mov && rm _p.mov
fi
# HDR (HLG-tagged 10-bit HEVC), 4K 15 s
mk hdr_4k.mov -f lavfi -i "testsrc2=s=3840x2160:r=30" "${aud[@]}" -t 15 -vf format=p010le -c:v hevc_videotoolbox -profile:v main10 -b:v 40M -tag:v hvc1 -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -c:a aac -shortest
# Short WEBM and AVI to exercise containers
mk short_720.webm -f lavfi -i "testsrc2=s=1280x720:r=24" -t 8 -c:v libvpx-vp9 -b:v 2M -deadline realtime
mk short_480.avi -f lavfi -i "testsrc2=s=854x480:r=25" "${aud[@]}" -t 8 -c:v mpeg4 -q:v 3 -c:a mp3 -shortest 2>/dev/null || true
ls -la
