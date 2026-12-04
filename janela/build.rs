use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new("io.github.micmute").qml_files(["qml/Main.qml"]),
    )
    .qt_module("Gui")
    .qt_module("Widgets")
    .qt_module("Quick")
    .qt_module("QuickControls2")
    .file("src/backend.rs")
    .cpp_file("src/app.cpp")
    .build();
}
