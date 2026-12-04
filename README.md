# MicMute para Linux (COSMIC e KDE Plasma)

Muta/desmuta o microfone com uma tecla de atalho global. É a versão Linux do MicMute
do Windows, feita em **Rust + Qt 6 (Kirigami)**.

São dois programas:

- **`micmute`**: fica na bandeja e faz tudo (atalho, microfone, sons, aviso na tela).
  É só Rust, sem Qt: usa ~5 MiB de memória, inclusive com o aviso aparecendo.
- **`micmute-janela`**: a janela de configurações (Qt/Kirigami). Só roda enquanto
  está aberta e conversa com o `micmute` pelo D-Bus. Fechar a janela encerra esse
  processo, e o `micmute` continua na bandeja.

## Baixar

Na página de [Releases](https://github.com/Marcio2AA/micmute-linux/releases):

- **AppImage** (qualquer distribuição recente, com Wayland):
  ```
  chmod +x MicMute-*-x86_64.AppImage
  ./MicMute-*-x86_64.AppImage
  ```
  Precisa do `pactl` (pacote `libpulse`/`pulseaudio-utils`) e do PipeWire no sistema.
  Foi gerado num Arch atualizado, então pede uma glibc recente.
- **Arch Linux**: `sudo pacman -U micmute-*-x86_64.pkg.tar.zst`

Os dois são gerados pelo GitHub Actions (`.github/workflows/release.yml`) a cada tag
`v*`. Para gerar o AppImage à mão num Arch: `./packaging/build-appimage.sh`.

## Instalar (NixOS)

```
nix build path:.        # gera ./result/bin/micmute e ./result/bin/micmute-janela
nix run path:.          # roda direto
nix develop path:.      # shell com Rust + Qt para `cargo run --release`
```

No PC ele já está no flake do sistema (/etc/nixos, input `micmute`). Depois de mexer
no código: `cd /etc/nixos && nix flake update micmute` e
`sudo nixos-rebuild switch --flake /etc/nixos`.

## Instalar (Arch Linux)

```
cd arch && makepkg -si
```

Isso compila, instala `/usr/bin/micmute` e `/usr/bin/micmute-janela` e coloca o app
no menu do KDE.
Para remover: `sudo pacman -R micmute`.

Para só testar sem instalar: `cargo run --release` (no NixOS, dentro do `nix develop`).

## Como funciona

| Recurso | Como foi feito no Linux |
|---|---|
| Mutar/desmutar | PipeWire (pela camada do PulseAudio, via `pactl`) |
| Estado sempre atualizado | `pactl subscribe`: o PipeWire avisa quando algo muda, sem ficar consultando |
| Atalho global (COSMIC) | Atalho personalizado do COSMIC que roda `micmute --alternar` (arquivo `~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom`; os outros atalhos do arquivo são mantidos). Aparece em *Configurações → Teclado → Atalhos personalizados* |
| Atalho global (KDE) | KGlobalAccel (serviço de atalhos do KDE). O atalho também aparece em *Configurações do Sistema → Atalhos → MicMute* |
| Visual no COSMIC | Kirigami com Breeze claro/escuro, conforme o modo do COSMIC ao abrir o app |
| Aviso na tela | Superfície layer-shell do Wayland desenhada em Rust (smithay-client-toolkit + tiny-skia + ab_glyph, fonte do `fc-match`). Fica acima de tudo, não pega cliques nem foco. A conexão e a memória do aviso só existem enquanto ele aparece. Não funciona em sessões X11 |
| Bandeja | StatusNotifierItem (crate `ksni`). Clique: abre; clique do meio: muta/desmuta |
| Sons | Bipes gerados pelo app e tocados com `pw-play` |
| Configuração | `~/.config/micmute/config.toml` |
| Iniciar com o sistema | `~/.config/autostart/io.github.micmute.desktop` |

## Linha de comando e D-Bus

```
micmute                # abre a janela (inicia o app, se não estiver rodando)
micmute --minimizado   # inicia só na bandeja
micmute --alternar     # muta/desmuta (usa a instância aberta, se houver)

busctl --user call io.github.micmute /io/github/micmute io.github.micmute Toggle
busctl --user call io.github.micmute /io/github/micmute io.github.micmute GetState
```

A janela usa a mesma interface: `GetState`, `SetOption`, `StartCapture`,
`KeyCaptured`... e escuta os sinais `Changed`, `Error`, `Raise` e `Quit`.

## Dicas de tecla

Ctrl, Shift ou Alt sozinhos não servem como atalho global. Boas escolhas:
**Pause**, **Scroll Lock**, **F13–F24** (muitos teclados e mouses gamer permitem
mapear botões para elas) ou combinações como **Super + Shift + M**.

## Estrutura

```
src/main.rs          micmute: instância única e linha de comando
src/daemon.rs        estado do app, serviço D-Bus e reação aos eventos
src/overlay.rs       aviso "Microfone mutado" (Wayland layer-shell)
src/audio.rs         PipeWire/PulseAudio
src/hotkey/          atalho global: cosmic.rs (COSMIC) e kde.rs (KGlobalAccel)
src/tray.rs          ícone da bandeja
src/sound.rs         bipes
src/keyname.rs       nome legível das teclas
src/config.rs        configuração e início automático
janela/src/main.rs   micmute-janela
janela/src/app.cpp   cria a QApplication e carrega o QML
janela/src/backend.rs  objeto exposto ao QML (cxx-qt), cliente D-Bus do micmute
janela/qml/Main.qml  janela (Kirigami)
```
