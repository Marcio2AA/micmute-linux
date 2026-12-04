// Atalho global pelo KGlobalAccel (serviço de atalhos do KDE, funciona no Wayland e no X11).
// O atalho fica salvo pelo próprio KDE e aparece em Configurações do Sistema → Atalhos → MicMute.

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::MatchRule;

const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const IFACE: &str = "org.kde.KGlobalAccel";
const COMPONENT: &str = "micmute";
const ACTION: &str = "alternar-microfone";

// flags do setShortcut
const SET_PRESENT: u32 = 2;
const NO_AUTOLOADING: u32 = 4;

fn action_id() -> Vec<String> {
    vec![
        COMPONENT.into(),
        ACTION.into(),
        "MicMute".into(),
        "Mutar / desmutar o microfone".into(),
    ]
}

#[derive(Clone)]
pub struct KdeHotkey {
    conn: Connection,
}

impl KdeHotkey {
    fn call<B>(&self, method: &str, body: &B) -> zbus::Result<zbus::message::Message>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        self.conn.call_method(Some(SERVICE), PATH, Some(IFACE), method, body)
    }

    /// Registra a ação no KDE e retorna o atalho salvo (0 = nenhum).
    pub fn register(conn: Connection) -> zbus::Result<(KdeHotkey, i32)> {
        let h = KdeHotkey { conn };
        h.call("doRegister", &(action_id(),))?;
        // sem NO_AUTOLOADING o KDE carrega o atalho que ele já tinha salvo
        let reply = h.call("setShortcut", &(action_id(), Vec::<i32>::new(), SET_PRESENT))?;
        let keys: Vec<i32> = reply.body().deserialize()?;
        Ok((h, keys.first().copied().unwrap_or(0)))
    }

    /// Define o atalho. Retorna o que ficou valendo: se for diferente do pedido,
    /// a tecla já está em uso por outra coisa.
    pub fn set(&self, combo: i32) -> zbus::Result<i32> {
        let keys: Vec<i32> = if combo == 0 { vec![] } else { vec![combo] };
        let reply = self.call("setShortcut", &(action_id(), keys, SET_PRESENT | NO_AUTOLOADING))?;
        let got: Vec<i32> = reply.body().deserialize()?;
        Ok(got.first().copied().unwrap_or(0))
    }

    /// Enquanto escolhe a tecla, os atalhos globais ficam suspensos para a janela recebê-la.
    pub fn block_all(&self, block: bool) {
        let _ = self.call("blockGlobalShortcuts", &(block,));
    }

    /// Ao sair: o KDE para de reservar a tecla para um app que não está rodando.
    pub fn set_inactive(&self) {
        let _ = self.call("setInactive", &(action_id(),));
    }

    /// Escuta o KDE: `on_pressed` quando o atalho é apertado,
    /// `on_changed` quando o atalho é trocado em Configurações do Sistema.
    pub fn listen(
        &self,
        on_pressed: impl Fn() + Send + 'static,
        on_changed: impl Fn(i32) + Send + 'static,
    ) -> zbus::Result<()> {
        let reply = self.call("getComponent", &(COMPONENT,))?;
        let comp_path: zbus::zvariant::OwnedObjectPath = reply.body().deserialize()?;

        let pressed_rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .path(comp_path)?
            .interface("org.kde.kglobalaccel.Component")?
            .member("globalShortcutPressed")?
            .build();
        let pressed = MessageIterator::for_match_rule(pressed_rule, &self.conn, Some(16))?;
        std::thread::spawn(move || {
            for msg in pressed.flatten() {
                if let Ok((comp, action, _ts)) = msg.body().deserialize::<(String, String, i64)>() {
                    if comp == COMPONENT && action == ACTION {
                        on_pressed();
                    }
                }
            }
        });

        let changed_rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .path(PATH)?
            .interface(IFACE)?
            .member("yourShortcutsChanged")?
            .build();
        let changed = MessageIterator::for_match_rule(changed_rule, &self.conn, Some(16))?;
        std::thread::spawn(move || {
            for msg in changed.flatten() {
                // (as actionId, a(ai) sequências de teclas)
                if let Ok((id, keys)) = msg.body().deserialize::<(Vec<String>, Vec<(Vec<i32>,)>)>() {
                    if id.first().map(String::as_str) == Some(COMPONENT)
                        && id.get(1).map(String::as_str) == Some(ACTION)
                    {
                        on_changed(keys.first().and_then(|(k,)| k.first().copied()).unwrap_or(0));
                    }
                }
            }
        });
        Ok(())
    }
}
