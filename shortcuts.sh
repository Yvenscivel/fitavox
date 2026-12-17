#!/bin/sh
# Adds the GNOME keyboard shortcuts of Fitavox, keeping any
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
  gsettings set "$key" command "gapplication action io.github.yvenscivel.Fitavox $4"
}

add fitavox-record "Fitavox: abrir ou parar" "<Ctrl><Shift><Alt>r" open-or-stop
add fitavox-controls "Fitavox: mostrar controle" "<Ctrl><Shift><Alt>t" toggle-controls
add fitavox-pause "Fitavox: pausar ou continuar" "<Ctrl><Shift><Alt>p" toggle-pause

# Shortcuts of the old name (YA Screen Recorder).
for old in kooha ya-record ya-controls ya-pause; do
  current=$(gsettings get $SCHEMA custom-keybindings)
  case "$current" in
    *"'$BASE/$old/'"*)
      gsettings reset-recursively "$SCHEMA.custom-keybinding:$BASE/$old/" 2>/dev/null || true
      gsettings set $SCHEMA custom-keybindings "$(echo "$current" | sed "s|'$BASE/$old/', \?||; s|, '$BASE/$old/'||; s|'$BASE/$old/'||")"
      ;;
  esac
done
