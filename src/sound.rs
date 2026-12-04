// Sinal sonoro de mutar/desmutar: dois bipes curtos (descendo = mutou, subindo = ativou),
// gerados como WAV e tocados pelo PipeWire (pw-play, com paplay de reserva).

use std::path::PathBuf;
use std::process::{Command, Stdio};

const RATE: u32 = 44100;

fn tone(samples: &mut Vec<i16>, freq: f32, ms: u32) {
    let n = RATE * ms / 1000;
    let fade = (RATE / 200) as f32; // 5 ms de rampa para não estalar
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let env = (i as f32 / fade).min(1.0).min((n - i) as f32 / fade);
        let v = (t * freq * std::f32::consts::TAU).sin() * env * 0.35;
        samples.push((v * i16::MAX as f32) as i16);
    }
}

fn wav(muted: bool) -> Vec<u8> {
    let mut s = Vec::new();
    if muted {
        tone(&mut s, 700.0, 70);
        tone(&mut s, 450.0, 110);
    } else {
        tone(&mut s, 500.0, 70);
        tone(&mut s, 850.0, 110);
    }
    let data_len = (s.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for v in s {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

fn file(muted: bool) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("micmute");
    let p = dir.join(if muted { "mutado.wav" } else { "ativo.wav" });
    if !p.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&p, wav(muted)).ok()?;
    }
    Some(p)
}

pub fn play_blocking(muted: bool) {
    let Some(p) = file(muted) else { return };
    for player in ["pw-play", "paplay"] {
        let ok = Command::new(player)
            .arg(&p)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return;
        }
    }
}

pub fn play(muted: bool) {
    std::thread::spawn(move || play_blocking(muted));
}
