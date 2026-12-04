import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import io.github.micmute

Kirigami.ApplicationWindow {
    id: root

    title: "MicMute"
    width: Kirigami.Units.gridUnit * 28
    height: Kirigami.Units.gridUnit * 31
    minimumWidth: Kirigami.Units.gridUnit * 24
    minimumHeight: Kirigami.Units.gridUnit * 26
    visible: true
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None

    function showWindow() {
        root.show()
        root.raise()
        root.requestActivate()
    }

    Backend {
        id: backend
        onShowRequested: root.showWindow()
        onQuitRequested: Qt.quit()
        onErrorMessage: text => {
            errorMsg.text = text
            errorMsg.visible = true
            root.showWindow()
        }
        onCapturingChanged: if (capturing) keyCatcher.forceActiveFocus()
    }

    // Fechar a janela encerra este processo; o MicMute continua na bandeja
    // (o aviso na tela e o atalho são do processo `micmute`).
    onClosing: backend.windowHidden()

    // recebe a tecla enquanto "Escolher tecla..." está ativo
    Item {
        id: keyCatcher
        focus: backend.capturing
        Keys.onShortcutOverride: event => event.accepted = backend.capturing
        Keys.onPressed: event => {
            if (!backend.capturing)
                return
            event.accepted = true
            let k = event.key
            const soModificador = [Qt.Key_Shift, Qt.Key_Control, Qt.Key_Meta, Qt.Key_Alt, Qt.Key_AltGr,
                                   Qt.Key_Super_L, Qt.Key_Super_R, Qt.Key_Hyper_L, Qt.Key_Hyper_R, Qt.Key_unknown, 0]
            if (soModificador.indexOf(k) >= 0)
                return // espera a tecla principal
            if (k === Qt.Key_Escape && event.modifiers === Qt.NoModifier) {
                backend.stopCapture()
                return
            }
            if (k === Qt.Key_Backtab)
                k = Qt.Key_Tab
            backend.keyCaptured(k, event.modifiers)
        }
    }

    pageStack.initialPage: Kirigami.ScrollablePage {
        title: "MicMute"

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            Kirigami.InlineMessage {
                id: errorMsg
                Layout.fillWidth: true
                type: Kirigami.MessageType.Warning
                showCloseButton: true
                visible: false
            }

            // estado atual
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: Kirigami.Units.gridUnit * 4
                radius: Kirigami.Units.cornerRadius
                color: backend.micState === 2 ? "#da4453"
                     : backend.micState === 1 ? "#27ae60"
                     : "#7f8c8d"
                Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }

                RowLayout {
                    anchors.centerIn: parent
                    spacing: Kirigami.Units.largeSpacing
                    Kirigami.Icon {
                        source: backend.micState === 1 ? "mic-on" : "mic-off"
                        implicitWidth: Kirigami.Units.iconSizes.medium
                        implicitHeight: Kirigami.Units.iconSizes.medium
                        isMask: true
                        color: "white"
                    }
                    QQC2.Label {
                        text: backend.micState === 2 ? "MICROFONE MUTADO"
                            : backend.micState === 1 ? "Microfone ativo"
                            : "Nenhum microfone encontrado"
                        color: "white"
                        font.bold: true
                        font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.5
                    }
                }
            }

            QQC2.Button {
                Layout.alignment: Qt.AlignHCenter
                text: backend.micState === 2 ? "Desmutar agora" : "Mutar agora"
                icon.name: backend.micState === 2 ? "mic-on" : "mic-off"
                enabled: backend.micState !== 0
                onClicked: backend.toggle()
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: "Tecla de atalho"
                }

                QQC2.Label {
                    Kirigami.FormData.label: "Atalho:"
                    text: backend.capturing ? "Aperte a tecla ou combinação… (Esc cancela)" : backend.shortcutText
                    font.bold: true
                    color: backend.capturing ? Kirigami.Theme.neutralTextColor
                         : backend.hasShortcut ? Kirigami.Theme.textColor
                         : Kirigami.Theme.disabledTextColor
                }

                RowLayout {
                    QQC2.Button {
                        text: backend.capturing ? "Cancelar" : "Escolher tecla…"
                        icon.name: backend.capturing ? "dialog-cancel" : "configure-shortcuts"
                        onClicked: backend.capturing ? backend.stopCapture() : backend.startCapture()
                    }
                    QQC2.Button {
                        text: "Limpar"
                        icon.name: "edit-clear"
                        enabled: backend.hasShortcut && !backend.capturing
                        onClicked: backend.clearShortcut()
                    }
                }

                QQC2.Label {
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 16
                    wrapMode: Text.WordWrap
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.disabledTextColor
                    text: backend.cosmic
                          ? "Boas opções: Pause, Scroll Lock, F13–F24 ou uma combinação como Super + Shift + M. " +
                            "O atalho também aparece em <a href=\"#\">Configurações → Teclado → Atalhos personalizados</a>."
                          : "Boas opções: Pause, Scroll Lock, F13–F24 ou uma combinação como Super + M. " +
                            "O atalho também aparece em <a href=\"#\">Configurações do Sistema → Atalhos</a>."
                    onLinkActivated: backend.openShortcutSettings()
                    HoverHandler { cursorShape: parent.hoveredLink ? Qt.PointingHandCursor : Qt.ArrowCursor }
                }

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: "Opções"
                }

                QQC2.CheckBox {
                    text: "Aplicar a todos os microfones (não só o padrão)"
                    checked: backend.allMics
                    onToggled: backend.setOption("allMics", checked ? 1 : 0)
                }
                QQC2.CheckBox {
                    text: "Tocar som ao mutar / desmutar"
                    checked: backend.sound
                    onToggled: backend.setOption("sound", checked ? 1 : 0)
                }
                QQC2.CheckBox {
                    text: "Aviso na tela quando mutado"
                    checked: backend.overlay
                    onToggled: backend.setOption("overlay", checked ? 1 : 0)
                }
                QQC2.ComboBox {
                    Kirigami.FormData.label: "Posição do aviso:"
                    enabled: backend.overlay
                    model: ["Inferior direito", "Inferior esquerdo", "Superior direito", "Superior esquerdo"]
                    currentIndex: backend.corner
                    onActivated: index => backend.setOption("corner", index)
                }
                QQC2.CheckBox {
                    text: "Iniciar com o sistema (minimizado)"
                    checked: backend.autostart
                    onToggled: backend.setOption("autostart", checked ? 1 : 0)
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.largeSpacing
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.disabledTextColor
                text: "Fechar a janela deixa o app rodando na bandeja do sistema."
            }
        }
    }
}
