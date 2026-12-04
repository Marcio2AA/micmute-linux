// Atalho global. Há dois jeitos, escolhidos pela área de trabalho em uso:
// - COSMIC: um atalho personalizado do próprio COSMIC que roda `micmute --alternar`
//   (aparece em Configurações → Teclado → Atalhos do teclado → Atalhos personalizados);
// - KDE Plasma (e demais): KGlobalAccel, o serviço de atalhos do KDE.

mod cosmic;
mod kde;

use zbus::blocking::Connection;

pub use cosmic::CosmicHotkey;
pub use kde::KdeHotkey;

/// A sessão atual é do COSMIC?
pub fn is_cosmic() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("COSMIC")))
        .unwrap_or(false)
}

#[derive(Clone)]
pub enum Hotkey {
    Kde(KdeHotkey),
    Cosmic(CosmicHotkey),
}

impl Hotkey {
    /// Prepara o atalho e retorna a combinação salva (0 = nenhuma).
    pub fn register(conn: Connection) -> Result<(Hotkey, i32), String> {
        if is_cosmic() {
            let (h, combo) = CosmicHotkey::register()?;
            Ok((Hotkey::Cosmic(h), combo))
        } else {
            let (h, combo) = KdeHotkey::register(conn).map_err(|e| e.to_string())?;
            Ok((Hotkey::Kde(h), combo))
        }
    }

    /// Define o atalho. Retorna o que ficou valendo: se for diferente do pedido,
    /// a tecla já está em uso por outra coisa.
    pub fn set(&self, combo: i32) -> Result<i32, String> {
        match self {
            Hotkey::Kde(h) => h.set(combo).map_err(|e| e.to_string()),
            Hotkey::Cosmic(h) => h.set(combo),
        }
    }

    /// Enquanto escolhe a tecla, o atalho atual fica suspenso para a janela recebê-la.
    pub fn block_all(&self, block: bool) {
        match self {
            Hotkey::Kde(h) => h.block_all(block),
            Hotkey::Cosmic(h) => h.suspend(block),
        }
    }

    /// Ao sair do app.
    pub fn set_inactive(&self) {
        match self {
            Hotkey::Kde(h) => h.set_inactive(),
            // no COSMIC o atalho continua valendo: `micmute --alternar` funciona
            // mesmo com o app fechado
            Hotkey::Cosmic(h) => h.suspend(false),
        }
    }

    /// `on_pressed`: atalho apertado (só no KDE; no COSMIC ele chega pelo D-Bus,
    /// via `micmute --alternar`). `on_changed`: atalho trocado nas configurações do sistema.
    pub fn listen(
        &self,
        on_pressed: impl Fn() + Send + 'static,
        on_changed: impl Fn(i32) + Send + 'static,
    ) -> Result<(), String> {
        match self {
            Hotkey::Kde(h) => h.listen(on_pressed, on_changed).map_err(|e| e.to_string()),
            Hotkey::Cosmic(h) => {
                h.watch(on_changed);
                Ok(())
            }
        }
    }
}

/// Abre a tela de atalhos das configurações do sistema.
pub fn open_shortcut_settings() {
    let (cmd, arg) = if is_cosmic() { ("cosmic-settings", "keyboard") } else { ("systemsettings", "kcm_keys") };
    let _ = std::process::Command::new(cmd).arg(arg).spawn();
}

/// Notificação do sistema (usada no aviso "continuo rodando na bandeja").
pub fn notify(conn: &Connection, title: &str, body: &str) {
    use std::collections::HashMap;
    let hints: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
    let _ = conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "MicMute",
            0u32,
            "microphone-sensitivity-muted-symbolic",
            title,
            body,
            Vec::<&str>::new(),
            hints,
            5000i32,
        ),
    );
}
