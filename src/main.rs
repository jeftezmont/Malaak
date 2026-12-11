mod auth;
mod credentials;
mod demo;
mod inbox;
mod photos;
mod telegram;
mod ui;

use serde_json::Value;
use std::io::{self, IsTerminal};
use std::process::ExitCode;

enum Backend {
    Live(telegram::Telegram),
    Demo(demo::Demo),
}

impl Backend {
    fn send(&mut self, request: Value) {
        match self {
            Self::Live(client) => client.send(request),
            Self::Demo(demo) => demo.send(request),
        }
    }
    fn receive(&mut self) -> Option<Value> {
        match self {
            Self::Live(client) => client.receive(0.0),
            Self::Demo(demo) => demo.receive(),
        }
    }
}

const HELP: &str = "\
Malaak · Telegram en tu terminal

  malaak                        Abrir Telegram (QR la primera vez)
  malaak -r, --resume           Retomar el último chat de esta sesión
  malaak login                  Vincular Telegram o abrir la sesión actual
  malaak --demo                 Probar con chats ficticios sin conexión
  malaak --version              Mostrar la versión

Para escanear el QR: Telegram → Ajustes → Dispositivos → Vincular dispositivo.
MALAAK_DATA_DIR permite elegir un directorio privado para la sesión.";

fn run() -> Result<(), String> {
    enum Start {
        Chats,
        Resume,
        Demo,
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    let start = match args.as_slice() {
        [] => Start::Chats,
        [arg] if arg == "login" => Start::Chats,
        [arg] if matches!(arg.as_str(), "-r" | "--resume" | "resume") => Start::Resume,
        [arg] if arg == "--demo" => Start::Demo,
        [arg] if arg == "--version" || arg == "-V" => {
            println!("Malaak {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        _ => return Err(HELP.into()),
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(
            "Este cliente necesita una terminal interactiva. Consulta malaak --help.".into(),
        );
    }
    let backend = if matches!(start, Start::Demo) {
        Backend::Demo(demo::Demo::new())
    } else {
        Backend::Live(telegram::Telegram::connect()?)
    };
    ui::run(backend, matches!(start, Start::Resume)).map_err(|e| e.to_string())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Malaak: {e}");
            ExitCode::FAILURE
        }
    }
}
