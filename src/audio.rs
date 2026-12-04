// Controle do microfone pelo servidor de áudio (PipeWire via camada compatível com PulseAudio).
// Usa o `pactl`, que vem no pacote libpulse (sempre presente com pipewire-pulse).

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

fn pactl(args: &[&str]) -> Option<String> {
    let out = Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn is_monitor(name: &str) -> bool {
    name.ends_with(".monitor")
}

/// Nome do microfone padrão (None se não houver um microfone de verdade).
fn default_source() -> Option<String> {
    let name = pactl(&["get-default-source"])?;
    if name.is_empty() || is_monitor(&name) || name == "auto_null" {
        return None;
    }
    Some(name)
}

/// Todos os microfones (ignora os "monitores" das saídas de som).
fn all_sources() -> Vec<String> {
    let Some(json) = pactl(&["-f", "json", "list", "sources"]) else {
        return vec![];
    };
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(&json) else {
        return vec![];
    };
    list.iter()
        .filter_map(|s| s.get("name")?.as_str().map(str::to_string))
        .filter(|n| !is_monitor(n))
        .collect()
}

/// None = nenhum microfone encontrado.
pub fn is_muted() -> Option<bool> {
    let name = default_source()?;
    let out = pactl(&["get-source-mute", &name])?;
    Some(out.to_ascii_lowercase().contains("yes"))
}

pub fn set_muted(mute: bool, all: bool) {
    let v = if mute { "1" } else { "0" };
    let targets = if all { all_sources() } else { default_source().into_iter().collect() };
    for name in targets {
        pactl(&["set-source-mute", &name, v]);
    }
}

/// Retorna o novo estado (true = mutado) ou None se não há microfone.
pub fn toggle(all: bool) -> Option<bool> {
    let cur = is_muted()?;
    set_muted(!cur, all);
    is_muted()
}

/// Fica escutando o servidor de áudio e chama `on_change` com o estado atual sempre que
/// algo muda (mute, microfone padrão, microfone ligado/desligado). Roda para sempre.
pub fn watch(on_change: impl Fn(Option<bool>) + Send + 'static) {
    std::thread::spawn(move || loop {
        on_change(is_muted());
        let child = Command::new("pactl")
            .arg("subscribe")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    // ex.: "Event 'change' on source #57", "Event 'change' on server #-1"
                    if line.contains("on source #") || line.contains("on server") {
                        on_change(is_muted());
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        // servidor de áudio reiniciou ou não está disponível: tenta de novo
        on_change(is_muted());
        std::thread::sleep(Duration::from_secs(2));
    });
}
