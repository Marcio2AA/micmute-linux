{
  description = "MicMute para Linux (Rust + Qt 6/Kirigami)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      kde = pkgs.kdePackages;

      # bibliotecas e módulos QML usados em tempo de compilação e execução
      qtDeps = [
        kde.qtbase
        kde.qtdeclarative
        kde.qtwayland
        kde.kirigami
        kde.qqc2-desktop-style
        kde.breeze-icons
        kde.breeze # esquemas de cores BreezeLight/BreezeDark (usados no COSMIC)
      ];

      # Qt "unificado": o qmake precisa ver qtbase + qtdeclarative juntos (arquivos .prl)
      qtEnv = pkgs.qt6.env "qt-micmute" [ kde.qtdeclarative kde.qtwayland ];

      # programas chamados pelo app (pactl, pw-play, fc-match para a fonte do aviso)
      runtimeBins = [ pkgs.pulseaudio pkgs.pipewire pkgs.fontconfig ];
    in
    {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "micmute";
        version = "1.1.0";
        src = pkgs.lib.cleanSourceWith {
          src = ./.;
          filter = path: _type:
            !(builtins.elem (baseNameOf path) [ "target" "arch" "result" ]);
        };
        cargoLock.lockFile = ./Cargo.lock;
        # gera os dois programas: micmute (bandeja, sem Qt) e micmute-janela (Qt)
        cargoBuildFlags = [ "--workspace" ];
        # testes só do micmute (a janela não tem testes e recompilaria o Qt à toa)
        cargoTestFlags = [ "-p" "micmute" ];
        # o setup hook do qtbase define QMAKE; trocar pelo qmake unificado
        preBuild = "export QMAKE=${qtEnv}/bin/qmake";

        nativeBuildInputs = [ kde.wrapQtAppsHook kde.qtbase pkgs.pkg-config ];
        buildInputs = qtDeps;

        qtWrapperArgs = [
          "--prefix PATH : ${pkgs.lib.makeBinPath runtimeBins}"
          "--prefix XDG_DATA_DIRS : ${kde.breeze}/share:${kde.breeze-icons}/share"
        ];

        postInstall = ''
          install -Dm644 io.github.micmute.desktop \
            $out/share/applications/io.github.micmute.desktop
        '';

        meta.mainProgram = "micmute";
      };

      devShells.${system}.default = pkgs.mkShell {
        inputsFrom = [ self.packages.${system}.default ];
        packages = [ pkgs.cargo pkgs.rustc pkgs.rust-analyzer pkgs.clippy pkgs.rustfmt ] ++ runtimeBins;
        # QML acha o Kirigami/LayerShell e os plugins do Qt ao rodar com `cargo run`
        shellHook = ''
          export QMAKE=${qtEnv}/bin/qmake
          export QML_IMPORT_PATH=${pkgs.lib.makeSearchPath kde.qtbase.qtQmlPrefix qtDeps}
          export QT_PLUGIN_PATH=${pkgs.lib.makeSearchPath kde.qtbase.qtPluginPrefix qtDeps}
        '';
      };
    };
}
