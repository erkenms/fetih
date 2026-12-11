#!/bin/sh
# The upscaler pack runs: a Python venv and the nomos2-plksr model, in build/tools.
set -e
tools="$(dirname "$0")/../../build/tools"
mkdir -p "$tools/models"
[ -x "$tools/venv/bin/python" ] || python3.12 -m venv "$tools/venv"
"$tools/venv/bin/pip" install -q numpy pillow safetensors spandrel torch
model="$tools/models/4xNomos2_realplksr_dysample.pth"
[ -f "$model" ] || curl -sfL -o "$model" \
  https://github.com/Phhofm/models/releases/download/4xNomos2_realplksr_dysample/4xNomos2_realplksr_dysample.pth
echo "96c8476ed2c42107628d10562b32ae89e7be3c2f7a53d29504823e9bafe8121d  $model" | shasum -a 256 -c
