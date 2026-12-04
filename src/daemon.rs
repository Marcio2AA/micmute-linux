// O "cérebro" do app: guarda o estado e reage a tudo (bandeja, atalho, microfone,
// janela de configurações). Tudo passa por um canal e é tratado numa única thread,
// então não há travas espalhadas pelo código.
//
// A janela de configurações (micmute-janela) é outro processo. Ela lê o estado e manda
// comandos pelo D-Bus (interface io.github.micmute) e escuta os sinais Changed, Error,
// Raise e Quit.

use crate::config::{autostart, Config};
use crate::hotkey::Hotkey;
use crate::overlay::Overlay;
use crate::tray::MicTray;
use crate::{audio, keyname, sound, BUS_NAME, BUS_PATH};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use zbus::blocking::Connection;
use zbus::zvariant::Type;

pub enum Event {
    Toggle,
    Show,
    MicState(Option<bool>),
    HotkeyPressed,
    HotkeyReady(Hotkey, i32),
    HotkeyFailed(String),
    ShortcutChanged(i32),
    SetOption(String, i32),
    StartCapture,
    StopCapture,
    KeyCaptured(i32, i32),
    ClearShortcut,
    OpenShortcutSettings,
    WindowHidden,
    UiExited,
    Quit,
}

/// O que a janela mostra. A ordem dos campos é o formato no D-Bus: tem que ser
/// igual à struct de mesmo nome em janela/src/backend.rs.
#[derive(Serialize, Deserialize, Type, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// 0 = sem microfone, 1 = ativo, 2 = mutado
    pub mic_state: i32,
    pub shortcut_text: String,
    pub has_shortcut: bool,
    pub capturing: bool,
    pub all_mics: bool,
    pub sound: bool,
    pub overlay: bool,
    pub corner: i32,
    pub autostart: bool,
    /// sessão do COSMIC (muda textos da janela)
    pub cosmic: bool,
}

#[derive(Default)]
struct Shared {
    snap: Mutex<Snapshot>,
    /// erro que aconteceu com a janela fechada; ela pega ao abrir
    pending_error: Mutex<String>,
}

/// `busctl --user call io.github.micmute /io/github/micmute io.github.micmute Toggle`
struct DbusService {
    tx: Sender<Event>,
    shared: Arc<Shared>,
}

impl DbusService {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
    }
}

#[zbus::interface(name = "io.github.micmute")]
impl DbusService {
    fn show(&self) {
        self.send(Event::Show);
    }
    fn toggle(&self) {
        self.send(Event::Toggle);
    }
    fn get_state(&self) -> Snapshot {
        self.shared.snap.lock().unwrap().clone()
    }
    fn take_error(&self) -> String {
        std::mem::take(&mut *self.shared.pending_error.lock().unwrap())
    }
    /// allMics, sound, overlay, autostart (0/1) ou corner (0 a 3)
    fn set_option(&self, name: String, value: i32) {
        self.send(Event::SetOption(name, value));
    }
    fn start_capture(&self) {
        self.send(Event::StartCapture);
    }
    fn stop_capture(&self) {
        self.send(Event::StopCapture);
    }
    /// tecla escolhida na janela (códigos do Qt: event.key e event.modifiers)
    fn key_captured(&self, key: i32, modifiers: i32) {
        self.send(Event::KeyCaptured(key, modifiers));
    }
    fn clear_shortcut(&self) {
        self.send(Event::ClearShortcut);
    }
    fn open_shortcut_settings(&self) {
        self.send(Event::OpenShortcutSettings);
    }
    /// a janela foi fechada
    fn window_hidden(&self) {
        self.send(Event::WindowHidden);
    }
    fn quit(&self) {
        self.send(Event::Quit);
    }
}

#[derive(PartialEq)]
enum HotkeyStatus {
    Loading,
    Ready,
    Failed,
}

struct Daemon {
    conn: Connection,
    tx: Sender<Event>,
    shared: Arc<Shared>,

    cfg: Config,
    mic_state: i32,
    combo: i32,
    hotkey: Option<Hotkey>,
    hotkey_status: HotkeyStatus,
    capturing: bool,
    autostart: bool,
    cosmic: bool,

    tray: Option<ksni::blocking::Handle<MicTray>>,
    tray_shown: (i32, String),
    overlay: Overlay,
    ui_alive: bool,
}

pub fn run(conn: Connection, start_hidden: bool) {
    let (tx, rx) = channel();
    let shared = Arc::new(Shared::default());

    if let Err(e) = conn
        .object_server()
        .at(BUS_PATH, DbusService { tx: tx.clone(), shared: shared.clone() })
    {
        eprintln!("micmute: não foi possível publicar o serviço D-Bus: {e}");
    }

    let cfg = Config::load();
    let mut d = Daemon {
        conn: conn.clone(),
        tx: tx.clone(),
        shared,
        cfg,
        mic_state: 0,
        combo: 0,
        hotkey: None,
        hotkey_status: HotkeyStatus::Loading,
        capturing: false,
        autostart: autostart::is_enabled(),
        cosmic: crate::hotkey::is_cosmic(),
        tray: None,
        tray_shown: (-1, String::new()),
        overlay: Overlay::default(),
        ui_alive: false,
    };

    // bandeja
    use ksni::blocking::TrayMethods;
    match (MicTray { state: 0, shortcut: String::new(), tx: tx.clone() })
        .assume_sni_available(true)
        .spawn()
    {
        Ok(h) => d.tray = Some(h),
        Err(e) => eprintln!("micmute: bandeja indisponível: {e}"),
    }

    // estado do microfone (avisado pelo PipeWire sempre que muda)
    let t = tx.clone();
    audio::watch(move |m| {
        let _ = t.send(Event::MicState(m));
    });

    // atalho global (o serviço do KDE pode demorar um pouco a subir no início da sessão)
    let t = tx.clone();
    std::thread::spawn(move || {
        let mut last_err = String::new();
        for _ in 0..20 {
            match Hotkey::register(conn.clone()) {
                Ok((h, combo)) => {
                    let (t1, t2) = (t.clone(), t.clone());
                    if let Err(e) = h.listen(
                        move || {
                            let _ = t1.send(Event::HotkeyPressed);
                        },
                        move |c| {
                            let _ = t2.send(Event::ShortcutChanged(c));
                        },
                    ) {
                        eprintln!("micmute: não consegui escutar o atalho: {e}");
                    }
                    let _ = t.send(Event::HotkeyReady(h, combo));
                    return;
                }
                Err(e) => last_err = e,
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let _ = t.send(Event::HotkeyFailed(last_err));
    });

    if !start_hidden {
        d.open_ui();
    }
    d.publish();

    for ev in rx {
        if !d.handle(ev) {
            break;
        }
        d.publish();
    }
    d.overlay.set(false, 0);
}

impl Daemon {
    /// Retorna false para encerrar o app.
    fn handle(&mut self, ev: Event) -> bool {
        match ev {
            Event::Toggle => self.toggle(),
            Event::HotkeyPressed => {
                if !self.capturing {
                    self.toggle();
                }
            }
            Event::Show => self.open_ui(),
            Event::MicState(m) => self.apply_state(m),
            Event::HotkeyReady(h, combo) => {
                self.hotkey = Some(h);
                self.hotkey_status = HotkeyStatus::Ready;
                self.combo = combo;
            }
            Event::HotkeyFailed(e) => {
                self.hotkey_status = HotkeyStatus::Failed;
                self.error(format!("Não foi possível preparar o atalho global: {e}"));
            }
            Event::ShortcutChanged(c) => self.combo = c,
            Event::SetOption(name, v) => self.set_option(&name, v),
            Event::StartCapture => {
                if let Some(h) = &self.hotkey {
                    h.block_all(true);
                }
                self.capturing = true;
            }
            Event::StopCapture => self.stop_capture(),
            Event::KeyCaptured(key, mods) => {
                self.stop_capture();
                self.set_combo(key | (mods & keyname::MODS));
            }
            Event::ClearShortcut => {
                self.stop_capture();
                self.set_combo(0);
            }
            Event::OpenShortcutSettings => crate::hotkey::open_shortcut_settings(),
            Event::WindowHidden => self.window_hidden(),
            Event::UiExited => {
                self.ui_alive = false;
                self.stop_capture();
            }
            Event::Quit => {
                self.stop_capture();
                if let Some(h) = &self.hotkey {
                    h.set_inactive();
                }
                if let Some(t) = self.tray.take() {
                    let _ = t.shutdown();
                }
                self.emit("Quit", &());
                return false;
            }
        }
        true
    }

    fn toggle(&mut self) {
        let r = audio::toggle(self.cfg.all_mics);
        if let Some(m) = r {
            if self.cfg.sound {
                sound::play(m);
            }
        }
        self.apply_state(r);
    }

    fn apply_state(&mut self, m: Option<bool>) {
        self.mic_state = match m {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        };
    }

    fn set_option(&mut self, name: &str, v: i32) {
        let on = v != 0;
        match name {
            "allMics" => self.cfg.all_mics = on,
            "sound" => self.cfg.sound = on,
            "overlay" => self.cfg.overlay = on,
            "corner" => self.cfg.corner = v.clamp(0, 3),
            "autostart" => {
                if let Err(e) = autostart::set(on) {
                    self.error(format!("Não foi possível alterar o início automático: {e}"));
                }
                self.autostart = autostart::is_enabled();
                return;
            }
            _ => return,
        }
        self.cfg.save();
    }

    fn stop_capture(&mut self) {
        if !self.capturing {
            return;
        }
        if let Some(h) = &self.hotkey {
            h.block_all(false);
        }
        self.capturing = false;
    }

    fn set_combo(&mut self, wanted: i32) {
        let Some(h) = self.hotkey.clone() else {
            self.error("O serviço de atalhos não está disponível.".into());
            return;
        };
        match h.set(wanted) {
            Ok(got) => {
                self.combo = got;
                if got != wanted {
                    self.error(format!(
                        "O atalho \"{}\" já está sendo usado por outro programa ou pelo sistema. Escolha outra tecla.",
                        keyname::describe(wanted)
                    ));
                }
            }
            Err(e) => self.error(format!("Não foi possível definir o atalho: {e}")),
        }
    }

    fn window_hidden(&mut self) {
        self.stop_capture();
        if self.cfg.close_hint_shown {
            return;
        }
        self.cfg.close_hint_shown = true;
        self.cfg.save();
        crate::hotkey::notify(
            &self.conn,
            "MicMute continua rodando",
            "O app fica na bandeja do sistema. Clique com o botão direito no ícone para sair.",
        );
    }

    /// Mostra o erro na janela (abrindo a janela, se estiver fechada).
    fn error(&mut self, msg: String) {
        eprintln!("micmute: {msg}");
        if self.ui_alive {
            self.emit("Error", &(msg,));
        } else {
            *self.shared.pending_error.lock().unwrap() = msg;
            self.open_ui();
        }
    }

    /// Abre a janela de configurações (ou traz para a frente, se já estiver aberta).
    fn open_ui(&mut self) {
        if self.ui_alive {
            self.emit("Raise", &());
            return;
        }
        // fica ao lado deste executável (no NixOS, o "wrapper" com o ambiente do Qt)
        let exe = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("micmute-janela"))
            .filter(|p| p.exists())
            .unwrap_or_else(|| "micmute-janela".into());
        match std::process::Command::new(&exe).spawn() {
            Ok(mut child) => {
                self.ui_alive = true;
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = tx.send(Event::UiExited);
                });
            }
            Err(e) => eprintln!("micmute: não consegui abrir {}: {e}", exe.display()),
        }
    }

    fn emit<B>(&self, signal: &str, body: &B)
    where
        B: Serialize + zbus::zvariant::DynamicType,
    {
        let _ = self.conn.emit_signal(None::<&str>, BUS_PATH, BUS_NAME, signal, body);
    }

    fn shortcut_text(&self) -> String {
        match self.hotkey_status {
            HotkeyStatus::Loading if self.combo == 0 => "(carregando...)".into(),
            HotkeyStatus::Failed if self.combo == 0 => "(indisponível)".into(),
            _ => keyname::describe(self.combo),
        }
    }

    /// Repassa o estado atual para a janela, a bandeja e o aviso na tela.
    fn publish(&mut self) {
        let snap = Snapshot {
            mic_state: self.mic_state,
            shortcut_text: self.shortcut_text(),
            has_shortcut: self.combo != 0,
            capturing: self.capturing,
            all_mics: self.cfg.all_mics,
            sound: self.cfg.sound,
            overlay: self.cfg.overlay,
            corner: self.cfg.corner,
            autostart: self.autostart,
            cosmic: self.cosmic,
        };
        let changed = {
            let mut cur = self.shared.snap.lock().unwrap();
            if *cur != snap {
                *cur = snap.clone();
                true
            } else {
                false
            }
        };
        if changed && self.ui_alive {
            self.emit("Changed", &snap);
        }

        let tray_now = (self.mic_state, keyname::describe(self.combo));
        if tray_now != self.tray_shown {
            if let Some(h) = &self.tray {
                let (state, shortcut) = tray_now.clone();
                h.update(move |t| {
                    t.state = state;
                    t.shortcut = shortcut;
                });
            }
            self.tray_shown = tray_now;
        }

        self.overlay.set(self.cfg.overlay && self.mic_state == 2, self.cfg.corner);
    }
}
