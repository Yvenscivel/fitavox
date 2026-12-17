<h1 align="center">
  <img alt="" src="data/icons/hicolor/256x256/apps/io.github.yvenscivel.Fitavox.png" width="160" height="160"/>
  <br>
  Fitavox
</h1>

<p align="center"><strong>Gravador de tela e de áudio para o GNOME, com cara de deck de fita: display preto, carretéis girando, teclas com LED e um laranja-sinal.</strong></p>

<p align="center"><img alt="Painel do Fitavox" src="docs/dashboard.png" width="760"/></p>

## O que ele faz

- **Quatro modos:** tela inteira, uma área que você desenha em cima de uma foto da sua tela, uma
  janela, ou **só áudio**, sem vídeo.
- **Fontes de som:** som do computador, microfone, ou os dois juntos, e dá para ligar ou desligar
  cada um no meio da gravação. No modo só áudio, grava em MP3, Ogg Opus ou WAV.
- **A janela fica com você:** em Área e Janela o Fitavox continua aberto durante a gravação (deixe
  ele fora da área). Em Tela inteira ele se esconde, a não ser que você desligue isso nos Ajustes.
- **Controle flutuante:** uma pílula pequena com o tempo, o nível do som, pausar, parar e
  esconder. Ela fica fora do vídeo: aparece sozinha quando não pode ser gravada (só áudio ou
  gravando uma janela). Gravando a tela, ela começa escondida; o atalho ou o ícone do dock mostra e
  esconde, e ela fica do jeito que você deixar (visível, ela aparece no vídeo; num segundo
  monitor, não).
- **Minhas gravações:** lista de vídeos e áudios com miniatura, duração e tamanho; tocar, mostrar
  na pasta, renomear e mandar para a lixeira.
- **Qualidade da imagem:** Full HD (1080p), HD (720p) ou SD (480p). Telas menores que a opção
  ficam no tamanho original.
- **Contagem animada** antes de começar, pausa sem buraco no arquivo, e o vídeo sai em MP4
  (H.264), WebM (VP8) ou Matroska.

<p align="center"><img alt="Gravando só áudio" src="docs/recording.png" width="760"/></p>

### Por que o controle não pode ficar visível na tela gravada?

No GNOME com Wayland, um aplicativo não consegue tirar a própria janela de uma gravação da tela
inteira: tudo que aparece no monitor gravado entra no vídeo. Por isso o controle se esconde nesses
modos e só aparece quando você chama.

## Atalhos

| Atalho | Ação |
| --- | --- |
| Ctrl + Shift + Alt + R | Abrir o app, ou parar e salvar a gravação |
| Ctrl + Shift + Alt + T | Mostrar ou esconder o controle flutuante |
| Ctrl + Shift + Alt + P | Pausar ou continuar |

O `install.sh` registra esses atalhos no GNOME (Configurações › Teclado › Atalhos personalizados).

## Instalar

Dependências (Ubuntu 26.04 ou mais novo):

```sh
sudo apt install rustc cargo libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev gstreamer1.0-pipewire gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

Compilar e instalar para o seu usuário (em `~/.local`, sem sudo):

```sh
git clone https://github.com/Yvenscivel/fitavox.git
cd fitavox
sh install.sh
```

Para remover: `sh uninstall.sh` (as gravações ficam).

## Testes do motor de gravação

Sem abrir a janela:

```sh
cargo build
./target/debug/fitavox --selftest-audio /tmp/a.mp3 4 both --pause
./target/debug/fitavox --selftest-video /tmp/v.mp4 3 --area --height 720
./target/debug/fitavox --selftest-grab /tmp/frame.png
./target/debug/fitavox --analyze /tmp/a.mp3
```

## Licença

MIT © 2026 Yvens Almeida. Veja [LICENSE](LICENSE).
