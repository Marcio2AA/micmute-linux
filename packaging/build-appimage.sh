#!/usr/bin/env bash
# Gera o AppImage do MicMute. Roda num Arch Linux atualizado (é o que o GitHub Actions
# usa, num contêiner archlinux:latest), a partir da raiz do projeto.
#
# Dependências: base-devel rust qt6-base qt6-declarative qt6-wayland kirigami
#               qqc2-desktop-style breeze breeze-icons wget patchelf file
set -euo pipefail

VERSION=${VERSION:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}
ARQ=x86_64
SAIDA="MicMute-${VERSION}-${ARQ}.AppImage"
export QMAKE=${QMAKE:-qmake6}
export APPIMAGE_EXTRACT_AND_RUN=1   # contêineres não têm FUSE

cargo build --release --locked

FERRAMENTAS=${FERRAMENTAS:-$PWD/target/appimage-tools}
mkdir -p "$FERRAMENTAS"
for f in linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage \
         linuxdeploy/linuxdeploy-plugin-qt/releases/download/continuous/linuxdeploy-plugin-qt-x86_64.AppImage; do
    [ -x "$FERRAMENTAS/$(basename "$f")" ] && continue
    wget -q -O "$FERRAMENTAS/$(basename "$f")" "https://github.com/$f"
    chmod +x "$FERRAMENTAS/$(basename "$f")"
done
export PATH="$FERRAMENTAS:$PATH"

rm -rf AppDir
mkdir -p AppDir/usr/share/applications AppDir/usr/share/color-schemes \
         AppDir/usr/share/icons/hicolor/scalable/apps AppDir/usr/plugins

# .desktop e ícone do app
sed 's/^Icon=.*/Icon=io.github.micmute/' io.github.micmute.desktop > AppDir/usr/share/applications/io.github.micmute.desktop
icone=$(find /usr/share/icons/breeze -path '*apps/48/*' -name 'audio-input-microphone.svg' | head -1)
[ -n "$icone" ] || icone=$(find /usr/share/icons/breeze -name 'audio-input-microphone.svg' | head -1)
cp -L "$icone" AppDir/usr/share/icons/hicolor/scalable/apps/io.github.micmute.svg

# esquemas de cores e ícones Breeze mínimos (ver AppRun)
cp -L /usr/share/color-schemes/BreezeLight.colors /usr/share/color-schemes/BreezeDark.colors AppDir/usr/share/color-schemes/
for tema in breeze breeze-dark; do
    destino=AppDir/usr/share/micmute-icons/icons/$tema
    mkdir -p "$destino"
    cp -L /usr/share/icons/$tema/index.theme "$destino/"
    for nome in mic-on mic-off dialog-cancel configure-shortcuts edit-clear dialog-close \
                dialog-warning dialog-information window-close; do
        (cd /usr/share/icons/$tema && find . -name "$nome.svg" -exec cp -L --parents {} "$OLDPWD/$destino/" \;)
    done
done

# plugins do Kirigami (tema da plataforma) e ícones/imagens SVG
cp -rL /usr/lib/qt6/plugins/kf6 AppDir/usr/plugins/

export QML_SOURCES_PATHS="$PWD/janela/qml:$PWD/packaging/appimage"
# o módulo QML do próprio app fica dentro do binário; isto é só para o scanner achá-lo
export QML_MODULES_PATHS="$PWD/target/cxxqt/qml_modules"
# o strip do linuxdeploy é antigo e não entende as libs atuais (.relr.dyn); as do Arch
# já vêm sem símbolos
export NO_STRIP=1
export EXTRA_QT_MODULES="waylandclient;svg"
export EXTRA_PLATFORM_PLUGINS=$(cd /usr/lib/qt6/plugins/platforms && ls libqwayland*.so | paste -sd';')

linuxdeploy-x86_64.AppImage --appdir AppDir \
    -e target/release/micmute -e target/release/micmute-janela \
    -d AppDir/usr/share/applications/io.github.micmute.desktop \
    -i AppDir/usr/share/icons/hicolor/scalable/apps/io.github.micmute.svg \
    --deploy-deps-only AppDir/usr/plugins/kf6 \
    --plugin qt \
    --custom-apprun packaging/appimage/AppRun

rm -rf AppDir/usr/qml/io   # cópia desnecessária do módulo do app (ver acima)

# O QtNetwork puxa o Kerberos, que precisa da libcom_err. O linuxdeploy deixa essa lib
# de fora por achar que todo sistema tem, mas nem todos têm (o NixOS, por exemplo).
cp -L /usr/lib/libcom_err.so.2 AppDir/usr/lib/

OUTPUT="$SAIDA" linuxdeploy-x86_64.AppImage --appdir AppDir --output appimage
echo "Gerado: $SAIDA"
