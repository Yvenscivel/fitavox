<div align="center">

<img src="data/icons/hicolor/256x256/apps/io.github.yvenscivel.Fitavox.png" width="148" alt="Fitavox icon"/>

# Fitavox

**A screen and audio recorder for GNOME that looks like a tape deck.**<br>
Record the full screen, an area, one window, or just the audio, with the sound of your computer, your microphone, or both.

[![License: MIT](https://img.shields.io/badge/license-MIT-ff5a1f)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Linux%20·%20GNOME%20·%20Wayland-161615)
![Rust](https://img.shields.io/badge/Rust-2024-dea584?logo=rust&logoColor=white)
![GTK](https://img.shields.io/badge/GTK%204-libadwaita-4a86cf)
![Languages](https://img.shields.io/badge/i18n-English%20·%20Português%20·%20Español-8d8c85)

[Features](#features) · [Screenshots](#screenshots) · [Install](#install) · [Shortcuts](#keyboard-shortcuts) · [FAQ](#faq) · [Contributing](#contributing) · [Português](#português)

<img src="docs/dashboard.png" width="860" alt="Fitavox main window"/>

</div>

## See it record

<div align="center">
<img src="docs/recording.gif" width="816" alt="Fitavox recording audio: the reels spin, the counter runs and the level meter moves"/>
</div>

## Features

- **Four modes:** full screen, an area you draw on a still of your screen, a single window, or **audio only** (MP3, Ogg Opus or WAV).
- **Computer sound and microphone,** each on or off, and you can switch them **while recording**.
- **Picture quality:** Full HD (1080p), HD (720p) or SD (480p). Smaller screens keep their own size.
- **A floating control** with the time, the sound level, pause, stop and hide. It never has to be in your video: it shows up by itself only when it can't be recorded, and otherwise stays hidden until you call it.
- **Your recordings at hand:** a library with thumbnails, duration and size; play, show in folder, rename or move to trash.
- **Pause without gaps,** a countdown before starting, MP4 (H.264), WebM (VP8) or Matroska output, 30 or 60 fps.
- **Global shortcuts** that work even with the window hidden, and actions you can bind to any key.
- **English, Portuguese and Spanish,** following your system language (English when it is none of these), or chosen in the settings.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/area.png" alt="Choosing an area on a still of the screen"/></td>
    <td width="50%"><img src="docs/settings.png" alt="Settings"/></td>
  </tr>
  <tr>
    <td align="center"><b>Area:</b> draw the part to record over a still of your screen</td>
    <td align="center"><b>Settings:</b> format, quality, frame rate, language and more</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/audio-mode.png" alt="Audio only mode"/></td>
    <td width="50%" align="center"><img src="docs/controls.png" alt="Floating control"/></td>
  </tr>
  <tr>
    <td align="center"><b>Audio only:</b> no video, just PC sound and/or microphone</td>
    <td align="center"><b>Floating control:</b> time, level, pause, stop, hide</td>
  </tr>
</table>

## Install

Fitavox needs GNOME on Wayland (it records through the desktop's screen-sharing portal). Tested on Ubuntu 26.04 with GNOME 50.

### Quick install (release package)

Download `fitavox-2.0.0-linux-x86_64.tar.gz` from the [latest release](https://github.com/Yvenscivel/fitavox/releases/latest), then:

```sh
sudo apt install libgtk-4-1 libadwaita-1-0 gstreamer1.0-pipewire gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
tar xzf fitavox-2.0.0-linux-x86_64.tar.gz
cd fitavox-2.0.0-linux-x86_64
sh install.sh
```

The package is built on Ubuntu 26.04 (needs GTK 4.20+, libadwaita 1.8+, glibc 2.39+).

### From source

**1. Build dependencies**

```sh
sudo apt install rustc cargo libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev gstreamer1.0-pipewire gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

**2. Build and install for your user** (into `~/.local`, no sudo):

```sh
git clone https://github.com/Yvenscivel/fitavox.git
cd fitavox
sh install.sh
```

Fitavox then shows up in your app list. `install.sh` also registers the keyboard shortcuts in GNOME.
To remove it: `sh uninstall.sh` (your recordings are kept).

## Usage

1. Pick a **mode** (screen, area, window or audio only) and switch the **inputs** you want.
2. Press **REC**. For video, GNOME asks which screen or window to share.
3. Stop with the **STOP** key, the floating control, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd>, or the stop button GNOME shows in the top bar.

Recordings go to `~/Videos/Fitavox` (you can change the folder in the settings).

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Alt</kbd> + <kbd>R</kbd> | Open Fitavox, or stop and save the recording |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd> | Show or hide the floating control |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> | Pause or resume |

More actions for your own shortcuts: `gapplication action io.github.yvenscivel.Fitavox <action>`, with
`toggle-record`, `stop`, `toggle-pause`, `toggle-controls`, `toggle-system-audio` or `toggle-mic`.

## FAQ

**Why does the floating control hide when I record the full screen?**
On GNOME with Wayland, an app cannot leave its own window out of a full-screen recording: whatever is on
the recorded monitor goes into the video. So in that mode the control starts hidden and appears only when
you ask for it (it then stays until you hide it). In audio only and window modes it shows up by itself.
On a second monitor it never gets in the way.

**Can I turn the cursor on or off during a recording?**
No. GNOME decides whether to draw the cursor when it starts sharing the screen. The sound inputs, on the
other hand, can be switched at any time.

**Does it work on X11 or other desktops?**
Fitavox is built for GNOME on Wayland. Other desktops with a ScreenCast portal may work but are not tested.

## Building and testing

```sh
cargo build
cargo test

# Recording engine, without the window
./target/debug/fitavox --selftest-audio /tmp/a.mp3 4 both --pause    # system sound + mic, with a pause
./target/debug/fitavox --selftest-audio /tmp/b.wav 4 system --toggle # switches PC sound off half way
./target/debug/fitavox --selftest-video /tmp/v.mp4 3 --area --height 720
./target/debug/fitavox --analyze /tmp/b.wav                          # duration, tracks, peak per second
```

Project layout:

```
src/recorder.rs   GStreamer pipeline: sources, live mute, encoders, pause, clean stop
src/portal.rs     ScreenCast portal (what GNOME shares with the app)
src/library.rs    recordings list, thumbnails and durations
src/i18n.rs       English / Portuguese / Spanish texts
src/ui/           main window, area selector, floating control, settings, reels
data/             desktop entry, icons, styles
```

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to report a
problem, add a translation or send a change.

## License

[MIT](LICENSE) © 2026 Yvens Almeida

---

## Português

**Fitavox** é um gravador de tela e de áudio para o GNOME com cara de deck de fita: display preto,
carretéis girando, teclas com LED e um laranja-sinal.

<div align="center">
<img src="docs/dashboard-pt.png" width="760" alt="Fitavox em português"/>
</div>

- **Quatro modos:** tela inteira, uma área que você desenha em cima de uma foto da sua tela, uma janela,
  ou **só áudio** (MP3, Ogg Opus ou WAV).
- **Som do PC e microfone,** cada um ligado ou desligado, e dá para trocar **no meio da gravação**.
- **Qualidade:** Full HD, HD ou SD.
- **Controle flutuante** com tempo, nível do som, pausar, parar e esconder, que nunca precisa aparecer
  no vídeo.
- **Biblioteca** com miniatura, duração e tamanho; tocar, mostrar na pasta, renomear e mandar para a lixeira.
- **Inglês, português e espanhol,** seguindo o idioma do sistema (inglês se for outro), ou escolhido nos Ajustes.

**Instalar:** baixe o pacote da [última release](https://github.com/Yvenscivel/fitavox/releases/latest) e siga a seção [Install](#install) (não precisa de Rust), ou compile do código:

```sh
git clone https://github.com/Yvenscivel/fitavox.git
cd fitavox
sh install.sh
```

**Atalhos:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd> abre ou para e salva,
<kbd>T</kbd> mostra ou esconde o controle, <kbd>P</kbd> pausa ou continua.
As gravações ficam em `~/Vídeos/Fitavox`.
