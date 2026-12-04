// Atalho global no COSMIC.
//
// O COSMIC não tem um serviço de atalhos para apps (nem o portal GlobalShortcuts), mas
// aceita atalhos personalizados que rodam um comando. Eles ficam no arquivo RON
// ~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom, que o compositor
// relê sozinho quando muda, e aparecem em Configurações → Teclado → Atalhos personalizados.
// O MicMute coloca lá uma entrada com o comando `micmute --alternar`; com o app aberto
// esse comando só avisa a instância aberta pelo D-Bus.
//
// Só a entrada do MicMute é mexida: as outras entradas do arquivo são copiadas como estão.

use crate::keyname::{ALT, CTRL, META, SHIFT};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Comando do atalho: `micmute --alternar`, ou o arquivo .AppImage com `--alternar`.
/// Já vem escapado para ir dentro de uma string RON.
fn command() -> String {
    let shell = match crate::config::appimage() {
        // entre aspas simples para o shell (com espaços no caminho, por exemplo)
        Some(app) => format!("'{}' --alternar", app.replace('\'', r"'\''")),
        None => "micmute --alternar".into(),
    };
    shell.replace('\\', r"\\").replace('"', r#"\""#)
}
const DESCRIPTION: &str = "MicMute: mutar / desmutar o microfone";
const SHORTCUTS_DIR: &str = "cosmic/com.system76.CosmicSettings.Shortcuts/v1";

#[derive(Clone)]
pub struct CosmicHotkey {
    /// atalho configurado (formato do Qt; 0 = nenhum)
    combo: Arc<Mutex<i32>>,
    /// suspenso enquanto a janela escolhe uma tecla nova
    suspended: Arc<Mutex<bool>>,
}

fn custom_path() -> PathBuf {
    crate::config::config_home().join(SHORTCUTS_DIR).join("custom")
}

/// Atalhos padrão do COSMIC (para avisar se a tecla já está em uso).
fn defaults_text() -> String {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let text = dirs
        .split(':')
        .filter(|d| !d.is_empty())
        .chain(["/run/current-system/sw/share", "/usr/local/share", "/usr/share"])
        .map(|d| PathBuf::from(d).join(SHORTCUTS_DIR).join("defaults"))
        .find_map(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    text
}

impl CosmicHotkey {
    pub fn register() -> Result<(CosmicHotkey, i32), String> {
        let combo = read_combo();
        let h = CosmicHotkey { combo: Arc::new(Mutex::new(combo)), suspended: Arc::new(Mutex::new(false)) };
        Ok((h, combo))
    }

    pub fn set(&self, wanted: i32) -> Result<i32, String> {
        let current = *self.combo.lock().unwrap();
        if wanted != 0 {
            let Some(b) = Binding::from_qt(wanted) else {
                return Err("essa tecla não pode ser usada em atalhos do COSMIC. Escolha outra.".into());
            };
            if in_use(&b) {
                return Ok(current);
            }
        }
        write_combo(wanted)?;
        *self.combo.lock().unwrap() = wanted;
        *self.suspended.lock().unwrap() = false;
        Ok(wanted)
    }

    /// Tira o atalho do COSMIC enquanto a janela escolhe a tecla (senão o COSMIC
    /// "come" a tecla atual e a janela nunca a recebe); `false` devolve o atalho.
    pub fn suspend(&self, on: bool) {
        let mut s = self.suspended.lock().unwrap();
        if *s == on {
            return;
        }
        *s = on;
        let combo = *self.combo.lock().unwrap();
        if combo == 0 {
            return; // não há atalho para tirar nem devolver
        }
        if let Err(e) = write_combo(if on { 0 } else { combo }) {
            eprintln!("micmute: {e}");
        }
    }

    /// Avisa quando o atalho é trocado fora do app (nas Configurações do COSMIC).
    pub fn watch(&self, on_changed: impl Fn(i32) + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || {
            let mtime = || std::fs::metadata(custom_path()).and_then(|m| m.modified()).ok();
            let mut last: Option<SystemTime> = mtime();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let now = mtime();
                if now == last {
                    continue;
                }
                last = now;
                if *me.suspended.lock().unwrap() {
                    continue;
                }
                let combo = read_combo();
                let mut cur = me.combo.lock().unwrap();
                if *cur != combo {
                    *cur = combo;
                    drop(cur);
                    on_changed(combo);
                }
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Leitura e escrita do arquivo `custom`

fn read_combo() -> i32 {
    let text = std::fs::read_to_string(custom_path()).unwrap_or_default();
    split_entries(&text)
        .unwrap_or_default()
        .iter()
        .find(|e| is_ours(&e.action))
        .and_then(|e| Binding::parse(&e.binding))
        .and_then(|b| b.to_qt())
        .unwrap_or(0)
}

fn write_combo(combo: i32) -> Result<(), String> {
    let path = custom_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("não consegui ler {}: {e}", path.display())),
    };
    let entries = split_entries(&text).ok_or_else(|| {
        format!("não entendi o arquivo de atalhos do COSMIC ({}); nada foi alterado", path.display())
    })?;

    let mut out = String::from("{\n");
    for e in entries.iter().filter(|e| !is_ours(&e.action)) {
        out.push_str(&format!("    {}: {},\n", e.binding.trim(), e.action.trim()));
    }
    if combo != 0 {
        let b = Binding::from_qt(combo).ok_or("tecla não suportada pelo COSMIC")?;
        out.push_str(&b.to_ron());
    }
    out.push_str("}\n");

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // cópia de segurança do arquivo original, uma vez só
    let backup = path.with_file_name("custom.antes-do-micmute");
    if !text.is_empty() && !backup.exists() {
        let _ = std::fs::write(&backup, &text);
    }
    let tmp = path.with_file_name(".custom.micmute-tmp");
    std::fs::write(&tmp, out).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("não consegui salvar {}: {e}", path.display()))
}

fn is_ours(action: &str) -> bool {
    let a = action.trim();
    a.starts_with("Spawn") && a.to_lowercase().contains("micmute") && a.contains("--alternar")
}

/// A combinação já é usada por um atalho do COSMIC (padrão ou personalizado)?
fn in_use(b: &Binding) -> bool {
    let custom = std::fs::read_to_string(custom_path()).unwrap_or_default();
    let custom = split_entries(&custom).unwrap_or_default();
    // atalho personalizado que não é do MicMute
    for e in &custom {
        if !is_ours(&e.action) && e.action.trim() != "Disable" && Binding::parse(&e.binding).as_ref() == Some(b) {
            return true;
        }
    }
    // atalho padrão que não foi desativado nos personalizados
    let disabled = |b: &Binding| {
        custom.iter().any(|e| e.action.trim() == "Disable" && Binding::parse(&e.binding).as_ref() == Some(b))
    };
    split_entries(&defaults_text())
        .unwrap_or_default()
        .iter()
        .filter_map(|e| Binding::parse(&e.binding))
        .any(|d| &d == b && !disabled(&d))
}

// ---------------------------------------------------------------------------
// Um mini-leitor de RON, só o suficiente para separar as entradas do mapa
// `{ (binding): Ação, ... }` sem estragar o que não for do MicMute.

struct Entry {
    binding: String,
    action: String,
}

/// `None` se o texto não parece um mapa RON bem formado.
fn split_entries(text: &str) -> Option<Vec<Entry>> {
    let body = strip_comments(text);
    let body = body.trim();
    if body.is_empty() {
        return Some(vec![]);
    }
    let inner = body.strip_prefix('{')?.strip_suffix('}')?;

    let mut parts = vec![];
    let (mut depth, mut start, mut in_str, mut esc) = (0i32, 0usize, false, false);
    for (i, c) in inner.char_indices() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 || in_str {
        return None;
    }
    parts.push(&inner[start..]);

    let mut entries = vec![];
    for p in parts.into_iter().map(str::trim).filter(|p| !p.is_empty()) {
        // a chave é o primeiro grupo "( ... )"; depois vem ':' e a ação
        let close = matching_paren(p)?;
        let rest = p[close + 1..].trim_start().strip_prefix(':')?;
        entries.push(Entry { binding: p[..=close].to_string(), action: rest.trim().to_string() });
    }
    Some(entries)
}

fn matching_paren(s: &str) -> Option<usize> {
    if !s.starts_with('(') {
        return None;
    }
    let (mut depth, mut in_str, mut esc) = (0, false, false);
    for (i, c) in s.char_indices() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Tira comentários `// ...` e `/* ... */` (fora de strings).
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_str, mut esc) = (false, false);
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_str = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Combinação de teclas: formato do Qt <-> formato do COSMIC (nomes de keysym do xkb)

#[derive(Debug, PartialEq, Eq)]
struct Binding {
    super_: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// nome do keysym, em minúsculas para comparar
    key: String,
}

/// Teclas especiais: (código Qt, keysym do xkb)
const KEYS: &[(i32, &str)] = &[
    (0x0100_0000, "Escape"),
    (0x0100_0001, "Tab"),
    (0x0100_0003, "BackSpace"),
    (0x0100_0004, "Return"),
    (0x0100_0005, "KP_Enter"),
    (0x0100_0006, "Insert"),
    (0x0100_0007, "Delete"),
    (0x0100_0008, "Pause"),
    (0x0100_0009, "Print"),
    (0x0100_000a, "Sys_Req"),
    (0x0100_0010, "Home"),
    (0x0100_0011, "End"),
    (0x0100_0012, "Left"),
    (0x0100_0013, "Up"),
    (0x0100_0014, "Right"),
    (0x0100_0015, "Down"),
    (0x0100_0016, "Prior"),
    (0x0100_0017, "Next"),
    (0x0100_0024, "Caps_Lock"),
    (0x0100_0025, "Num_Lock"),
    (0x0100_0026, "Scroll_Lock"),
    (0x0100_0055, "Menu"),
    (0x0100_0070, "XF86AudioLowerVolume"),
    (0x0100_0071, "XF86AudioMute"),
    (0x0100_0072, "XF86AudioRaiseVolume"),
    (0x0100_0080, "XF86AudioPlay"),
    (0x0100_0081, "XF86AudioStop"),
    (0x0100_0082, "XF86AudioPrev"),
    (0x0100_0083, "XF86AudioNext"),
    (0x0100_0113, "XF86AudioMicMute"),
    (0x20, "space"),
    (0x27, "apostrophe"),
    (0x2c, "comma"),
    (0x2d, "minus"),
    (0x2e, "period"),
    (0x2f, "slash"),
    (0x3b, "semicolon"),
    (0x3d, "equal"),
    (0x5b, "bracketleft"),
    (0x5c, "backslash"),
    (0x5d, "bracketright"),
    (0x60, "grave"),
];

impl Binding {
    fn from_qt(combo: i32) -> Option<Binding> {
        let k = combo & !(SHIFT | CTRL | ALT | META) & !0x2000_0000;
        let key = if let Some((_, name)) = KEYS.iter().find(|(q, _)| *q == k) {
            name.to_string()
        } else if (0x0100_0030..=0x0100_0052).contains(&k) {
            format!("F{}", k - 0x0100_0030 + 1)
        } else if (0x30..=0x39).contains(&k) || (0x41..=0x5a).contains(&k) {
            char::from_u32(k as u32)?.to_ascii_lowercase().to_string()
        } else {
            return None;
        };
        Some(Binding {
            super_: combo & META != 0,
            ctrl: combo & CTRL != 0,
            alt: combo & ALT != 0,
            shift: combo & SHIFT != 0,
            key: key.to_ascii_lowercase(),
        })
    }

    fn to_qt(&self) -> Option<i32> {
        let k = &self.key;
        let code = if let Some((q, _)) = KEYS.iter().find(|(_, n)| n.eq_ignore_ascii_case(k)) {
            *q
        } else if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=35).contains(n)) {
            0x0100_0030 + n - 1
        } else if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
            k.to_ascii_uppercase().chars().next()? as i32
        } else {
            return None;
        };
        let mut combo = code;
        if self.super_ {
            combo |= META;
        }
        if self.ctrl {
            combo |= CTRL;
        }
        if self.alt {
            combo |= ALT;
        }
        if self.shift {
            combo |= SHIFT;
        }
        Some(combo)
    }

    /// Lê a chave de uma entrada: `(modifiers: [Super, Alt], key: "m", ...)`.
    fn parse(text: &str) -> Option<Binding> {
        let mods = field(text, "modifiers")?;
        let mods = mods.trim().strip_prefix('[')?;
        let mods = &mods[..mods.find(']')?];
        let mut b = Binding { super_: false, ctrl: false, alt: false, shift: false, key: String::new() };
        for m in mods.split(',').map(str::trim).filter(|m| !m.is_empty()) {
            match m {
                "Super" => b.super_ = true,
                "Ctrl" => b.ctrl = true,
                "Alt" => b.alt = true,
                "Shift" => b.shift = true,
                _ => return None,
            }
        }
        // key: "m"  ou  key: Some("m")
        let key = field(text, "key")?.trim_start();
        let key = key.strip_prefix("Some(").unwrap_or(key).trim_start();
        let key = key.strip_prefix('"')?;
        b.key = key[..key.find('"')?].to_ascii_lowercase();
        Some(b)
    }

    fn to_ron(&self) -> String {
        let mut mods = vec![];
        if self.super_ {
            mods.push("Super");
        }
        if self.ctrl {
            mods.push("Ctrl");
        }
        if self.alt {
            mods.push("Alt");
        }
        if self.shift {
            mods.push("Shift");
        }
        let mods: String = mods.iter().map(|m| format!("            {m},\n")).collect();
        // devolve o nome com as maiúsculas do xkb (ex.: Scroll_Lock)
        let key = KEYS
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(&self.key))
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| if self.key.starts_with('f') && self.key.len() > 1 { self.key.to_uppercase() } else { self.key.clone() });
        format!(
            "    (\n        modifiers: [\n{mods}        ],\n        key: \"{key}\",\n        description: Some(\"{DESCRIPTION}\"),\n    ): Spawn(\"{}\"),\n",
            command()
        )
    }
}

/// Texto logo depois de `nome:` (fora de strings), só no nível de cima da chave.
fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut search = 0;
    while let Some(pos) = text[search..].find(name) {
        let i = search + pos;
        let before_ok = i == 0 || !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let after = &text[i + name.len()..];
        if before_ok {
            if let Some(rest) = after.trim_start().strip_prefix(':') {
                return Some(rest);
            }
        }
        search = i + name.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: &str = r#"{
    (modifiers: [Super, Alt], key: "Escape"): Terminate,
    (modifiers: [Super], key: "m"): Maximize,
    // comentário
    (modifiers: [], key: "XF86AudioMicMute"): System(InputVolumeMute),
}"#;

    #[test]
    fn le_os_padroes() {
        let e = split_entries(DEFAULTS).unwrap();
        assert_eq!(e.len(), 3);
        let b = Binding::parse(&e[1].binding).unwrap();
        assert_eq!(b.to_qt(), Some(META | 0x4d));
        assert_eq!(e[2].action, "System(InputVolumeMute)");
    }

    #[test]
    fn ida_e_volta() {
        for combo in [0x0100_0008, META | 0x4d, CTRL | SHIFT | 0x0100_0035, 0x0100_0026, ALT | 0x31] {
            let b = Binding::from_qt(combo).unwrap();
            let ron = format!("{{\n{}}}", b.to_ron());
            let e = split_entries(&ron).unwrap();
            assert_eq!(e.len(), 1);
            assert!(is_ours(&e[0].action));
            assert_eq!(Binding::parse(&e[0].binding).unwrap().to_qt(), Some(combo), "{ron}");
        }
    }

    #[test]
    fn formato_de_saida() {
        let b = Binding::from_qt(META | 0x0100_0026).unwrap();
        assert_eq!(
            b.to_ron(),
            "    (\n        modifiers: [\n            Super,\n        ],\n        key: \"Scroll_Lock\",\n        description: Some(\"MicMute: mutar / desmutar o microfone\"),\n    ): Spawn(\"micmute --alternar\"),\n"
        );
    }

    #[test]
    fn preserva_outras_entradas() {
        let txt = "{\n    (\n        modifiers: [\n            Super,\n        ],\n        key: \"t\",\n        description: Some(\"Term, (com vírgula)\"),\n    ): Spawn(\"cosmic-term\"),\n}\n";
        let e = split_entries(txt).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].action, "Spawn(\"cosmic-term\")");
        assert!(e[0].binding.contains("Term, (com vírgula)"));
    }

    #[test]
    fn arquivo_quebrado_nao_e_mexido() {
        assert!(split_entries("{ (modifiers: [Super], key: \"t\"): Spawn(\"x\"").is_none());
    }

    #[test]
    fn padroes_do_sistema() {
        // só roda fora do sandbox do Nix (onde o arquivo do COSMIC existe)
        let t = defaults_text();
        if t.is_empty() {
            return;
        }
        let e = split_entries(&t).expect("defaults do COSMIC ilegível");
        let n = e.iter().filter(|e| Binding::parse(&e.binding).is_some()).count();
        assert!(n > 50, "só {n} atalhos lidos de {}", e.len());
        let super_esc = Binding::from_qt(META | 0x0100_0000).unwrap();
        assert!(e.iter().any(|x| Binding::parse(&x.binding).as_ref() == Some(&super_esc)));
    }
}
