// Ponto de entrada da janela de configurações: cria a QApplication (necessária para o
// estilo nativo do KDE no Kirigami) e carrega a interface QML.
#include <QApplication>
#include <QDir>
#include <QFile>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QStandardPaths>

namespace {

bool isCosmic()
{
    const auto desktops = qEnvironmentVariable("XDG_CURRENT_DESKTOP").split(QLatin1Char(':'));
    for (const auto &d : desktops)
        if (d.compare(QLatin1String("COSMIC"), Qt::CaseInsensitive) == 0)
            return true;
    return false;
}

// Modo claro/escuro escolhido em Configurações → Aparência do COSMIC.
bool cosmicIsDark()
{
    const QString path = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
        + QStringLiteral("/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark");
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
        return true; // padrão do COSMIC
    return f.readAll().trimmed() != "false";
}

// Fora do KDE não existe kdeglobals: sem isto o Kirigami ficaria sempre no Breeze claro.
// O KColorScheme lê o esquema de cores do arquivo indicado nesta propriedade do app.
void applyCosmicLook()
{
    const bool dark = cosmicIsDark();
    const QString scheme = QStandardPaths::locate(
        QStandardPaths::GenericDataLocation,
        dark ? QStringLiteral("color-schemes/BreezeDark.colors") : QStringLiteral("color-schemes/BreezeLight.colors"));
    if (!scheme.isEmpty())
        qApp->setProperty("KDE_COLOR_SCHEME_PATH", scheme);

    // ícones da interface (mic-on, configure-shortcuts...) vêm do Breeze, que acompanha o app
    const QString theme = QIcon::themeName();
    if (theme.isEmpty() || theme == QLatin1String("hicolor") || theme == QLatin1String("Cosmic"))
        QIcon::setThemeName(dark ? QStringLiteral("breeze-dark") : QStringLiteral("breeze"));
}

} // namespace

extern "C" int micmute_run_app()
{
    static int argc = 1;
    static char name[] = "micmute";
    static char *argv[] = {name, nullptr};

    QApplication::setDesktopFileName(QStringLiteral("io.github.micmute"));
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("MicMute"));
    QApplication::setOrganizationName(QStringLiteral("micmute"));
    if (isCosmic())
        applyCosmicLook();
    // ícones que faltarem no tema do sistema (GNOME, por exemplo) vêm do Breeze
    QIcon::setFallbackThemeName(QStringLiteral("breeze"));
    QApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("mic-on")));
    // fechar a janela encerra este processo (o `micmute` continua na bandeja)
    QApplication::setQuitOnLastWindowClosed(true);

    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));

    QQmlApplicationEngine engine;
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app,
                     [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    engine.loadFromModule("io.github.micmute", "Main");
    return app.exec();
}
