use std::path::PathBuf;
use std::process::ExitCode;

use doppio_server::config::Config;
use doppio_server::{extract, logging, parser};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("openapi") => {
            print!("{}", doppio_server::api::openapi_json());
            ExitCode::SUCCESS
        }
        Some("serve") => run(serve),
        Some("health") => run(health),
        Some("recover-article") => recover(args, false),
        Some("list-backup-articles") => recover(args, true),
        Some(command @ ("verify-backup" | "stage-backup")) => {
            let Some(snapshot) = args.next().map(PathBuf::from) else {
                return usage();
            };
            let destination = if command == "stage-backup" {
                let Some(path) = args.next().map(PathBuf::from) else {
                    return usage();
                };
                Some(path)
            } else {
                None
            };
            let files = args
                .next()
                .map(PathBuf::from)
                .unwrap_or_else(|| snapshot.with_file_name("files"));
            if args.next().is_some() {
                return usage();
            }
            let result = match &destination {
                Some(path) => doppio_server::store::stage_backup(&snapshot, &files, path),
                None => doppio_server::store::verify_backup(&snapshot, &files),
            };
            match result {
                Ok(count) => {
                    let noun = if count == 1 { "file" } else { "files" };
                    if destination.is_some() {
                        println!(
                            "Rehearsed a restore and staged the database and {count} original {noun}."
                        );
                    } else {
                        println!("Checked the database and {count} original {noun}.");
                    }
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("Backup verification failed. {}", err.message);
                    ExitCode::FAILURE
                }
            }
        }
        Some(parser::COMMAND) => match extract::answer_one() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        _ => usage(),
    }
}

fn recover(mut args: impl Iterator<Item = std::ffi::OsString>, list: bool) -> ExitCode {
    let (Some(snapshot), Some(user)) = (args.next().map(PathBuf::from), args.next()) else {
        return usage();
    };
    let Some(user) = user.to_str() else {
        return usage();
    };
    let result = if list {
        let (Some(to), None) = (args.next(), args.next()) else {
            return usage();
        };
        doppio_server::store::list_backup_articles(&snapshot, user, to.as_ref())
    } else {
        let id = args.next().and_then(|id| id.to_str()?.parse().ok());
        let (Some(id), Some(to), files, None) = (id, args.next(), args.next(), args.next()) else {
            return usage();
        };
        let files = match files {
            Some(arg) if arg == "--text-only" => None,
            Some(dir) => Some(PathBuf::from(dir)),
            None => Some(snapshot.with_file_name("files")),
        };
        doppio_server::store::recover_article(&snapshot, files.as_deref(), user, id, to.as_ref())
    };
    match result {
        Ok(count) => {
            let plural = if count == 1 { "" } else { "s" };
            if list {
                println!("Listed {count} article{plural}.");
            } else {
                println!("Recovered one article with {count} highlight{plural}.");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Article recovery failed. {}", err.message);
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: doppio <serve|health|openapi>
       doppio verify-backup SNAPSHOT [FILES_DIRECTORY]
       doppio stage-backup SNAPSHOT NEW_DIRECTORY [FILES_DIRECTORY]
       doppio list-backup-articles SNAPSHOT USERNAME NEW_DIRECTORY
       doppio recover-article SNAPSHOT USERNAME DOCUMENT_ID NEW_DIRECTORY [FILES_DIRECTORY|--text-only]"
    );
    ExitCode::from(2)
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
    logging::start();
    doppio_server::app::run(config)
        .await
        .map(|()| true)
        .map_err(|err| err.to_string())
}

async fn health(config: Config) -> Result<bool, String> {
    Ok(doppio_server::health::check(&config).await)
}
