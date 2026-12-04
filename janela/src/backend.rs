// Objeto que a interface QML usa. Ele não guarda nada: espelha o estado do processo
// `micmute` (na bandeja) e repassa os comandos para ele pelo D-Bus.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// 0 = sem microfone, 1 = ativo, 2 = mutado
        #[qproperty(i32, mic_state)]
        #[qproperty(QString, shortcut_text)]
        #[qproperty(bool, has_shortcut)]
        #[qproperty(bool, capturing)]
        #[qproperty(bool, all_mics)]
        #[qproperty(bool, sound)]
        #[qproperty(bool, overlay)]
        #[qproperty(i32, corner)]
        #[qproperty(bool, autostart)]
        /// sessão do COSMIC (muda textos da interface)
        #[qproperty(bool, cosmic)]
        type Backend = super::BackendRust;

        #[qinvokable]
        fn toggle(self: &Backend);
        /// allMics, sound, overlay, autostart (0/1) ou corner (0 a 3)
        #[qinvokable]
        fn set_option(self: &Backend, name: &QString, value: i32);
        #[qinvokable]
        fn start_capture(self: &Backend);
        #[qinvokable]
        fn stop_capture(self: &Backend);
        /// tecla capturada na janela (códigos do Qt: event.key e event.modifiers)
        #[qinvokable]
        fn key_captured(self: &Backend, key: i32, modifiers: i32);
        #[qinvokable]
        fn clear_shortcut(self: &Backend);
        /// a janela foi fechada
        #[qinvokable]
        fn window_hidden(self: &Backend);
        #[qinvokable]
        fn open_shortcut_settings(self: &Backend);

        /// o `micmute` pediu para a janela vir para a frente
        #[qsignal]
        fn show_requested(self: Pin<&mut Backend>);
        /// o `micmute` foi encerrado (Sair na bandeja)
        #[qsignal]
        fn quit_requested(self: Pin<&mut Backend>);
        #[qsignal]
        fn error_message(self: Pin<&mut Backend>, text: QString);
    }

    impl cxx_qt::Threading for Backend {}
    impl cxx_qt::Initialize for Backend {}
}

use crate::{BUS_NAME, BUS_PATH};
use core::pin::Pin;
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MsgType;
use zbus::zvariant::Type;
use zbus::MatchRule;

/// Mesmo formato da struct `Snapshot` em src/daemon.rs (a ordem dos campos importa).
#[derive(Serialize, Deserialize, Type, Clone, Default)]
struct Snapshot {
    mic_state: i32,
    shortcut_text: String,
    has_shortcut: bool,
    capturing: bool,
    all_mics: bool,
    sound: bool,
    overlay: bool,
    corner: i32,
    autostart: bool,
    cosmic: bool,
}

pub struct BackendRust {
    mic_state: i32,
    shortcut_text: QString,
    has_shortcut: bool,
    capturing: bool,
    all_mics: bool,
    sound: bool,
    overlay: bool,
    corner: i32,
    autostart: bool,
    cosmic: bool,
}

impl Default for BackendRust {
    fn default() -> Self {
        BackendRust {
            mic_state: 0,
            shortcut_text: QString::from("(carregando...)"),
            has_shortcut: false,
            capturing: false,
            all_mics: false,
            sound: true,
            overlay: true,
            corner: 0,
            autostart: false,
            cosmic: false,
        }
    }
}

static DBUS: OnceLock<Connection> = OnceLock::new();

fn call<B>(method: &str, body: &B)
where
    B: Serialize + zbus::zvariant::DynamicType,
{
    if let Some(c) = DBUS.get() {
        if let Err(e) = c.call_method(Some(BUS_NAME), BUS_PATH, Some(BUS_NAME), method, body) {
            eprintln!("micmute-janela: {method}: {e}");
        }
    }
}

impl cxx_qt::Initialize for qobject::Backend {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let conn = match Connection::session() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("micmute-janela: sem D-Bus de sessão: {e}");
                return;
            }
        };
        let _ = DBUS.set(conn.clone());

        std::thread::spawn(move || {
            // escuta antes de ler o estado, para não perder nenhuma mudança
            let rule = MatchRule::builder()
                .msg_type(MsgType::Signal)
                .path(BUS_PATH)
                .and_then(|r| r.interface(BUS_NAME))
                .map(|r| r.build());
            let signals = rule.and_then(|r| MessageIterator::for_match_rule(r, &conn, Some(32)));

            let state = conn
                .call_method(Some(BUS_NAME), BUS_PATH, Some(BUS_NAME), "GetState", &())
                .and_then(|m| m.body().deserialize::<Snapshot>());
            match state {
                Ok(s) => {
                    let _ = qt.queue(move |b| b.apply(s));
                }
                Err(_) => {
                    // aberta sem o micmute rodando: abre o app de verdade (que traz a
                    // própria janela) e fecha esta
                    let exe = std::env::current_exe()
                        .ok()
                        .map(|p| p.with_file_name("micmute"))
                        .filter(|p| p.exists())
                        .unwrap_or_else(|| "micmute".into());
                    let _ = std::process::Command::new(exe).spawn();
                    let _ = qt.queue(|b| b.quit_requested());
                    return;
                }
            }
            if let Ok(m) = conn.call_method(Some(BUS_NAME), BUS_PATH, Some(BUS_NAME), "TakeError", &()) {
                if let Ok(text) = m.body().deserialize::<String>() {
                    if !text.is_empty() {
                        let _ = qt.queue(move |b| b.error_message(QString::from(&text)));
                    }
                }
            }

            let Ok(signals) = signals else { return };
            for msg in signals.flatten() {
                let member = msg.header().member().map(|m| m.to_string()).unwrap_or_default();
                match member.as_str() {
                    "Changed" => {
                        if let Ok(s) = msg.body().deserialize::<Snapshot>() {
                            let _ = qt.queue(move |b| b.apply(s));
                        }
                    }
                    "Error" => {
                        if let Ok(text) = msg.body().deserialize::<String>() {
                            let _ = qt.queue(move |b| b.error_message(QString::from(&text)));
                        }
                    }
                    "Raise" => {
                        let _ = qt.queue(|b| b.show_requested());
                    }
                    "Quit" => {
                        let _ = qt.queue(|b| b.quit_requested());
                    }
                    _ => {}
                }
            }
        });
    }
}

impl qobject::Backend {
    fn apply(mut self: Pin<&mut Self>, s: Snapshot) {
        self.as_mut().set_mic_state(s.mic_state);
        self.as_mut().set_shortcut_text(QString::from(&s.shortcut_text));
        self.as_mut().set_has_shortcut(s.has_shortcut);
        self.as_mut().set_capturing(s.capturing);
        self.as_mut().set_all_mics(s.all_mics);
        self.as_mut().set_sound(s.sound);
        self.as_mut().set_overlay(s.overlay);
        self.as_mut().set_corner(s.corner);
        self.as_mut().set_autostart(s.autostart);
        self.as_mut().set_cosmic(s.cosmic);
    }

    pub fn toggle(&self) {
        call("Toggle", &());
    }

    pub fn set_option(&self, name: &QString, value: i32) {
        call("SetOption", &(name.to_string(), value));
    }

    pub fn start_capture(&self) {
        call("StartCapture", &());
    }

    pub fn stop_capture(&self) {
        call("StopCapture", &());
    }

    pub fn key_captured(&self, key: i32, modifiers: i32) {
        call("KeyCaptured", &(key, modifiers));
    }

    pub fn clear_shortcut(&self) {
        call("ClearShortcut", &());
    }

    pub fn window_hidden(&self) {
        call("WindowHidden", &());
    }

    pub fn open_shortcut_settings(&self) {
        call("OpenShortcutSettings", &());
    }
}
