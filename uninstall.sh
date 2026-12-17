#!/bin/sh
# Removes YA Screen Recorder from ~/.local (recordings are kept).
PREFIX="$HOME/.local"
APP_ID=io.ya.ScreenRecorder
rm -f "$PREFIX/bin/ya-screen-recorder" \
  "$PREFIX/share/applications/$APP_ID.desktop" \
  "$PREFIX/share/metainfo/$APP_ID.metainfo.xml" \
  "$PREFIX/share/dbus-1/services/$APP_ID.service" \
  "$PREFIX/share/icons/hicolor/scalable/apps/$APP_ID.svg" \
  "$PREFIX/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" \
  "$PREFIX/share/icons/hicolor/symbolic/apps/ya-area-symbolic.svg"
echo "YA Screen Recorder removido. Suas gravações continuam na pasta de vídeos."
