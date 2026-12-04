// Configuração (~/.config/micmute/config.toml) e início automático (~/.config/autostart).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// aplicar a todos os microfones, não só o padrão
    pub all_mics: bool,
    /// tocar som ao mutar/desmutar
    pub sound: bool,
    /// aviso na tela quando mutado
    pub overlay: bool,
    /// 0 inf. dir., 1 inf. esq., 2 sup. dir., 3 sup. esq.
    pub corner: i32,
    /// já avisou que fechar a janela deixa o app na bandeja
    pub close_hint_shown: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { all_mics: false, sound: true, overlay: true, corner: 0, close_hint_shown: false }
    }
}

impl Config {
    fn path() -> PathBuf {
        config_home().join("micmute").join("config.toml")
    }

    pub fn load() -> Config {
        let mut c: Config = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        if !(0..=3).contains(&c.corner) {
            c.corner = 0;
        }
        c
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = toml::to_string(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

/// Caminho do arquivo .AppImage, quando o app roda de dentro de um.
pub fn appimage() -> Option<String> {
    std::env::var("APPIMAGE").ok().filter(|p| !p.is_empty())
}

pub mod autostart {
    use super::config_home;
    use std::path::PathBuf;

    fn path() -> PathBuf {
        config_home().join("autostart").join("io.github.micmute.desktop")
    }

    pub fn is_enabled() -> bool {
        path().exists()
    }

    pub fn set(on: bool) -> std::io::Result<()> {
        let p = path();
        if !on {
            return match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let exe = std::env::current_exe()?;
        // AppImage: o arquivo .AppImage (o executável de dentro só existe com ele aberto).
        // Instalado pelo sistema (pacote do Arch ou NixOS): só o nome, para sobreviver
        // a atualizações (no NixOS o caminho em /nix/store muda a cada versão).
        let exec = if let Some(app) = super::appimage() {
            format!("\"{app}\"")
        } else if exe.starts_with("/usr/bin") || exe.starts_with("/nix/store") {
            "micmute".to_string()
        } else {
            format!("\"{}\"", exe.display())
        };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &p,
            format!(
                "[Desktop Entry]\nType=Application\nName=MicMute\nComment=Muta/desmuta o microfone com uma tecla\nExec={exec} --minimizado\nIcon=audio-input-microphone\nTerminal=false\nX-KDE-autostart-phase=2\n"
            ),
        )
    }
}
