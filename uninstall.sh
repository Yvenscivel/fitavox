#!/bin/sh
# Removes Fitavox from ~/.local (recordings are kept).
PREFIX="$HOME/.local"
APP_ID=io.github.yvenscivel.Fitavox
rm -f "$PREFIX/bin/fitavox" \
  "$PREFIX/share/applications/$APP_ID.desktop" \
  "$PREFIX/share/metainfo/$APP_ID.metainfo.xml" \
  "$PREFIX/share/dbus-1/services/$APP_ID.service" \
  "$PREFIX/share/icons/hicolor/"*/apps/$APP_ID.png \
  "$PREFIX/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" \
  "$PREFIX/share/icons/hicolor/symbolic/apps/fitavox-area-symbolic.svg"
echo "Fitavox removido. Suas gravações continuam na pasta de vídeos."
