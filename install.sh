#!/bin/sh
# Builds Fitavox and installs it for the current user (~/.local).
# Build dependencies (Ubuntu): sudo apt install rustc cargo libgtk-4-dev \
#   libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
#   gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-ugly
set -e
cd "$(dirname "$0")"
PREFIX="$HOME/.local"
APP_ID=io.github.yvenscivel.Fitavox

cargo build --release

install -Dm755 target/release/fitavox "$PREFIX/bin/fitavox"
install -Dm644 data/$APP_ID.desktop "$PREFIX/share/applications/$APP_ID.desktop"
install -Dm644 data/$APP_ID.metainfo.xml "$PREFIX/share/metainfo/$APP_ID.metainfo.xml"
mkdir -p "$PREFIX/share/dbus-1/services"
sed "s|@BINDIR@|$PREFIX/bin|" data/$APP_ID.service > "$PREFIX/share/dbus-1/services/$APP_ID.service"
for icon in data/icons/hicolor/*/apps/*; do
  rel=${icon#data/icons/}
  install -Dm644 "$icon" "$PREFIX/share/icons/$rel"
done

# Leftovers of the old name (YA Screen Recorder, io.ya.ScreenRecorder).
OLD_ID=io.ya.ScreenRecorder
rm -f "$PREFIX/bin/ya-screen-recorder" \
  "$PREFIX/share/applications/$OLD_ID.desktop" \
  "$PREFIX/share/metainfo/$OLD_ID.metainfo.xml" \
  "$PREFIX/share/dbus-1/services/$OLD_ID.service" \
  "$PREFIX/share/icons/hicolor/scalable/apps/$OLD_ID.svg" \
  "$PREFIX/share/icons/hicolor/symbolic/apps/$OLD_ID-symbolic.svg" \
  "$PREFIX/share/icons/hicolor/symbolic/apps/ya-area-symbolic.svg" \
  "$PREFIX/share/locale/"*/LC_MESSAGES/ya-screen-recorder.mo
rm -rf "$PREFIX/share/ya-screen-recorder" "$HOME/.cache/ya-screen-recorder"
if [ -f "$PREFIX/share/glib-2.0/schemas/$OLD_ID.gschema.xml" ]; then
  rm -f "$PREFIX/share/glib-2.0/schemas/$OLD_ID.gschema.xml"
  glib-compile-schemas "$PREFIX/share/glib-2.0/schemas" 2>/dev/null || true
fi

gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
# Let the session bus see the D-Bus service (used by the shortcuts).
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true

sh ./shortcuts.sh

echo
echo "Fitavox instalado em $PREFIX"
