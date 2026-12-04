// MicMute para Linux (COSMIC e KDE Plasma): muta/desmuta o microfone com um atalho global.
//
// Este é o programa que fica na bandeja. Ele não usa Qt: a janela de configurações é
// outro programa (micmute-janela), aberto só quando necessário.

mod audio;
mod config;
mod daemon;
mod hotkey;
mod keyname;
mod overlay;
mod sound;
mod tray;

use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

pub const BUS_NAME: &str = "io.github.micmute";
pub const BUS_PATH: &str = "/io/github/micmute";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("micmute [--minimizado] [--alternar]\n  --minimizado  inicia só na bandeja\n  --alternar    muta/desmuta (se o app já estiver aberto, usa ele)");
        return;
    }
    let toggle_only = args.iter().any(|a| a == "--alternar" || a == "--toggle");

    let conn = match Connection::session() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("micmute: sem conexão com o D-Bus de sessão: {e}");
            std::process::exit(1);
        }
    };

    // Instância única: se o nome já tem dono, pede para a instância aberta agir e sai.
    let reply = conn.request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into());
    if !matches!(reply, Ok(RequestNameReply::PrimaryOwner)) {
        let method = if toggle_only { "Toggle" } else { "Show" };
        let _ = conn.call_method(Some(BUS_NAME), BUS_PATH, Some(BUS_NAME), method, &());
        return;
    }
    if toggle_only {
        // nenhuma instância aberta: só alterna e sai
        let cfg = config::Config::load();
        if let Some(m) = audio::toggle(cfg.all_mics) {
            if cfg.sound {
                sound::play_blocking(m);
            }
        }
        return;
    }

    let start_hidden = args.iter().any(|a| a == "--minimizado" || a == "--minimized");
    daemon::run(conn, start_hidden);
}
