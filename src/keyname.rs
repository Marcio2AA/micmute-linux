// Nome legível de um atalho no formato do Qt (código da tecla | modificadores).

pub const SHIFT: i32 = 0x0200_0000;
pub const CTRL: i32 = 0x0400_0000;
pub const ALT: i32 = 0x0800_0000;
pub const META: i32 = 0x1000_0000;
pub const MODS: i32 = SHIFT | CTRL | ALT | META;

fn key_name(k: i32) -> String {
    let s = match k {
        0x0100_0000 => "Esc",
        0x0100_0001 => "Tab",
        0x0100_0003 => "Backspace",
        0x0100_0004 => "Enter",
        0x0100_0005 => "Enter (teclado numérico)",
        0x0100_0006 => "Insert",
        0x0100_0007 => "Delete",
        0x0100_0008 => "Pause",
        0x0100_0009 => "Print Screen",
        0x0100_000a => "SysRq",
        0x0100_0010 => "Home",
        0x0100_0011 => "End",
        0x0100_0012 => "Seta esquerda",
        0x0100_0013 => "Seta para cima",
        0x0100_0014 => "Seta direita",
        0x0100_0015 => "Seta para baixo",
        0x0100_0016 => "Page Up",
        0x0100_0017 => "Page Down",
        0x0100_0024 => "Caps Lock",
        0x0100_0025 => "Num Lock",
        0x0100_0026 => "Scroll Lock",
        0x0100_0055 => "Menu",
        0x0100_0070 => "Volume -",
        0x0100_0071 => "Mudo (volume)",
        0x0100_0072 => "Volume +",
        0x0100_0080 => "Play/Pause (mídia)",
        0x0100_0081 => "Stop (mídia)",
        0x0100_0082 => "Faixa anterior (mídia)",
        0x0100_0083 => "Próxima faixa (mídia)",
        0x0100_0113 => "Mudo do microfone",
        0x20 => "Espaço",
        _ => "",
    };
    if !s.is_empty() {
        return s.to_string();
    }
    if (0x0100_0030..=0x0100_0052).contains(&k) {
        return format!("F{}", k - 0x0100_0030 + 1);
    }
    if (0x21..0x0100_0000).contains(&k) {
        if let Some(c) = char::from_u32(k as u32) {
            return c.to_uppercase().to_string();
        }
    }
    format!("Tecla 0x{k:X}")
}

pub fn describe(combo: i32) -> String {
    if combo == 0 {
        return "(nenhuma)".to_string();
    }
    let mut s = String::new();
    if combo & CTRL != 0 {
        s.push_str("Ctrl + ");
    }
    if combo & SHIFT != 0 {
        s.push_str("Shift + ");
    }
    if combo & ALT != 0 {
        s.push_str("Alt + ");
    }
    if combo & META != 0 {
        s.push_str("Super + ");
    }
    s.push_str(&key_name(combo & !MODS & !0x2000_0000));
    s
}
