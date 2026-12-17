#!/bin/sh
# Builds YA Screen Recorder and installs it for the current user (~/.local).
# Build dependencies (Ubuntu): sudo apt install rustc cargo libgtk-4-dev \
#   libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
#   gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-ugly
set -e
cd "$(dirname "$0")"
PREFIX="$HOME/.local"
APP_ID=io.ya.ScreenRecorder

cargo build --release

install -Dm755 target/release/ya-screen-recorder "$PREFIX/bin/ya-screen-recorder"
install -Dm644 data/$APP_ID.desktop "$PREFIX/share/applications/$APP_ID.desktop"
install -Dm644 data/$APP_ID.metainfo.xml "$PREFIX/share/metainfo/$APP_ID.metainfo.xml"
mkdir -p "$PREFIX/share/dbus-1/services"
sed "s|@BINDIR@|$PREFIX/bin|" data/$APP_ID.service > "$PREFIX/share/dbus-1/services/$APP_ID.service"
for icon in data/icons/hicolor/*/apps/*.svg; do
  rel=${icon#data/icons/}
  install -Dm644 "$icon" "$PREFIX/share/icons/$rel"
done

# Leftovers of the 1.x version (built with meson), no longer used.
rm -rf "$PREFIX/share/ya-screen-recorder"
rm -f "$PREFIX/share/locale/"*/LC_MESSAGES/ya-screen-recorder.mo
if [ -f "$PREFIX/share/glib-2.0/schemas/$APP_ID.gschema.xml" ]; then
  rm -f "$PREFIX/share/glib-2.0/schemas/$APP_ID.gschema.xml"
  glib-compile-schemas "$PREFIX/share/glib-2.0/schemas" 2>/dev/null || true
fi

gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
# Let the session bus see the D-Bus service (used by the shortcuts).
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true

sh ./shortcuts.sh

echo
echo "YA Screen Recorder instalado em $PREFIX"
