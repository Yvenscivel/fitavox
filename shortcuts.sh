#!/bin/sh
# Adds the GNOME keyboard shortcuts of YA Screen Recorder, keeping any
# other custom shortcut that is already there.
set -e
SCHEMA=org.gnome.settings-daemon.plugins.media-keys
BASE=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings

add() { # id name binding action
  path="$BASE/$1/"
  current=$(gsettings get $SCHEMA custom-keybindings)
  case "$current" in
    *"'$path'"*) ;;
    "@as []"|"[]") gsettings set $SCHEMA custom-keybindings "['$path']" ;;
    *) gsettings set $SCHEMA custom-keybindings "$(echo "$current" | sed "s|]$|, '$path']|")" ;;
  esac
  key="$SCHEMA.custom-keybinding:$path"
  gsettings set "$key" name "$2"
  gsettings set "$key" binding "$3"
  gsettings set "$key" command "gapplication action io.ya.ScreenRecorder $4"
}

add ya-record "YA Screen Recorder: abrir ou parar" "<Ctrl><Shift><Alt>r" open-or-stop
add ya-controls "YA Screen Recorder: mostrar controle" "<Ctrl><Shift><Alt>t" toggle-controls
add ya-pause "YA Screen Recorder: pausar ou continuar" "<Ctrl><Shift><Alt>p" toggle-pause

# The 1.x version used the id "kooha" for the record shortcut.
current=$(gsettings get $SCHEMA custom-keybindings)
case "$current" in
  *"'$BASE/kooha/'"*)
    gsettings reset-recursively "$SCHEMA.custom-keybinding:$BASE/kooha/" 2>/dev/null || true
    gsettings set $SCHEMA custom-keybindings "$(echo "$current" | sed "s|'$BASE/kooha/', \?||; s|, '$BASE/kooha/'||")"
    ;;
esac
