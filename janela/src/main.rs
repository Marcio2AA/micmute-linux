// Janela de configurações do MicMute. Quem guarda o estado é o processo `micmute`
// (na bandeja); esta janela só mostra e manda comandos para ele pelo D-Bus.

mod backend;

pub const BUS_NAME: &str = "io.github.micmute";
pub const BUS_PATH: &str = "/io/github/micmute";

extern "C" {
    fn micmute_run_app() -> i32;
}

fn main() {
    let code = unsafe { micmute_run_app() };
    std::process::exit(code);
}
