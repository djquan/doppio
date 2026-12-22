use std::process::ExitCode;

use doppio_server::config::Config;
use doppio_server::{extract, parser};

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    match command.as_deref() {
        Some("openapi") => {
            print!("{}", doppio_server::api::openapi_json());
            ExitCode::SUCCESS
        }
        Some("serve") => run(serve),
        Some("health") => run(health),
        Some(parser::COMMAND) => match extract::answer_one() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        _ => {
            eprintln!("usage: doppio <serve|health|openapi>");
            ExitCode::from(2)
        }
    }
}

fn run<F: std::future::Future<Output = Result<bool, String>>>(
    command: impl FnOnce(Config) -> F,
) -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("cannot start the runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(command(config));
    // Long enough to close the database. A copy of a large one can take longer, and Docker kills
    // what does not end.
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config) -> Result<bool, String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    doppio_server::app::run(config)
        .await
        .map(|()| true)
        .map_err(|err| err.to_string())
}

async fn health(config: Config) -> Result<bool, String> {
    Ok(doppio_server::health::check(&config).await)
}
