use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("openapi") => {
            print!("{}", doppio_server::api::openapi_json());
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: doppio <serve|health|openapi>");
            ExitCode::from(2)
        }
    }
}
