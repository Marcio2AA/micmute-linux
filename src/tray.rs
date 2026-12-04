// Ícone na bandeja do sistema (StatusNotifierItem: KDE Plasma e COSMIC).

use crate::daemon::Event;
use std::sync::mpsc::Sender;
use ksni::menu::StandardItem;
use ksni::MenuItem;

pub struct MicTray {
    /// 0 = sem microfone, 1 = ativo, 2 = mutado
    pub state: i32,
    pub shortcut: String,
    pub tx: Sender<Event>,
}

impl ksni::Tray for MicTray {
    fn id(&self) -> String {
        "micmute".into()
    }

    fn title(&self) -> String {
        "MicMute".into()
    }

    fn icon_name(&self) -> String {
        match self.state {
            // nomes do padrão freedesktop: existem nos temas Cosmic, Adwaita e Breeze
            1 => "microphone-sensitivity-high-symbolic",
            2 => "microphone-sensitivity-muted-symbolic",
            _ => "microphone-disabled-symbolic",
        }
        .into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let estado = match self.state {
            1 => "Microfone ativo",
            2 => "MICROFONE MUTADO",
            _ => "Nenhum microfone encontrado",
        };
        ksni::ToolTip {
            title: format!("MicMute — {estado}"),
            description: format!(
                "Atalho: {}<br/>Clique do meio: mutar/desmutar",
                self.shortcut
            ),
            icon_name: String::new(),
            icon_pixmap: vec![],
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Event::Show);
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Event::Toggle);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Abrir".into(),
                icon_name: "window-new-symbolic".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(Event::Show);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: if self.state == 2 { "Desmutar".into() } else { "Mutar".into() },
                icon_name: if self.state == 2 {
                    "microphone-sensitivity-high-symbolic".into()
                } else {
                    "microphone-sensitivity-muted-symbolic".into()
                },
                enabled: self.state != 0,
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(Event::Toggle);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Sair".into(),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(Event::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}
