#!/bin/sh
# A Mac app of a built program, in OUT: bundle.sh client|launcher PROGRAM ICON.png OUT
# Signed with CODESIGN_IDENTITY; without one, "ad hoc": it runs, but a player must allow a
# launcher downloaded with a browser.
set -e
name="$1" program="$2" icon="$3" app="$4/Fetih Online.app/Contents"
rm -rf "$4/Fetih Online.app"
mkdir -p "$app/MacOS" "$app/Resources"
cp "$program" "$app/MacOS/$name"
cp "$(dirname "$0")/../$name/Info.plist" "$app/"
set="$(mktemp -d)/icon.iconset"
mkdir "$set"
for size in 16 32 128 256; do
  sips -z $size $size "$icon" --out "$set/icon_${size}x$size.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double "$icon" --out "$set/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$app/Resources/icon.icns"
rm -r "$(dirname "$set")"
if [ -n "$CODESIGN_IDENTITY" ]; then
  codesign --force --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$4/Fetih Online.app"
else
  codesign --force --sign - "$4/Fetih Online.app"
fi
