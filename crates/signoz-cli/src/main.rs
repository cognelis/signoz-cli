use std::io::{self, Write};

use clap::{CommandFactory, Parser, error::ErrorKind};
use signoz_cli::args::{Cli, Command, OutputFormat, SkillsCommand};
use signoz_cli::dispatch;
use signoz_cli::output::{emit_error, emit_success, exit_code, json_mode};

#[tokio::main]
async fn main() {
    let first = std::env::args_os().nth(1);
    if matches!(
        first.as_deref().and_then(std::ffi::OsStr::to_str),
        Some("__complete-language" | "__complete-profiles")
    ) {
        #[derive(clap::Parser)]
        struct CompletionOptions {
            #[arg(long)]
            config_file: Option<std::path::PathBuf>,
        }
        let options = <CompletionOptions as clap::Parser>::parse_from(std::env::args_os().skip(1));
        let path = options.config_file.as_deref();
        if first.as_deref() == Some(std::ffi::OsStr::new("__complete-language")) {
            let lang = signoz_cli::completion::language_from(path);
            println!(
                "{}",
                if lang == signoz_cli::args::Language::Zh {
                    "zh"
                } else {
                    "en"
                }
            );
        } else {
            let mut out = io::stdout().lock();
            for name in signoz_cli::completion::profiles_from(path) {
                if writeln!(out, "{name}").is_err() {
                    break;
                }
            }
        }
        return;
    }
    if std::env::args_os().len() == 1 {
        let mut cmd = Cli::command();
        let _ = cmd.print_long_help();
        println!();
        return;
    }
    if std::env::args_os().skip(1).eq(["-v"]) {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut cli = match Cli::try_parse().and_then(|cli| {
        signoz_cli::args::validate_global_flags()?;
        Ok(cli)
    }) {
        Ok(cli) => cli,
        Err(error) if error.kind() == ErrorKind::DisplayVersion => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Err(error) if error.kind() == ErrorKind::DisplayHelp => {
            let _ = error.print();
            return;
        }
        Err(error) => {
            let arguments: Vec<_> = std::env::args().collect();
            let format = requested_output_format(&arguments);
            let raw = arguments.iter().any(|argument| argument == "--raw");
            if json_mode(format, raw) {
                emit_error(
                    format,
                    raw,
                    signoz_client::ErrorCode::Validation,
                    &error.to_string(),
                    None,
                    Some("Run `signoz-cli --help` or the subcommand's `--help`"),
                );
            } else {
                // Clap's rendering keeps multi-line usage errors and the help shown for a
                // missing subcommand readable; the single-line text writer would escape them.
                let _ = error.print();
            }
            std::process::exit(2);
        }
    };
    if cli.json || cli.output == OutputFormat::Raw {
        cli.raw |= cli.output == OutputFormat::Raw;
        cli.output = OutputFormat::Json;
    }
    match dispatch::run(&cli).await {
        Ok(result) => {
            let failure_code = result.failure_code;
            // A completed check still emits the normal report, including to --out-file.
            let drift = matches!(
                cli.command,
                Command::Skills {
                    command: SkillsCommand::Status { check: true, .. }
                }
            ) && result
                .data
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| row["status"] != "current"));
            if cli.verbose {
                let _ = writeln!(
                    io::stderr().lock(),
                    "signoz-cli: command={} status={} elapsedMs={}",
                    result.command,
                    result.meta.status.unwrap_or_default(),
                    result.meta.elapsed_ms.unwrap_or_default()
                );
            }
            if let Err(error) = (if let Some(path) = &cli.out_file
                && failure_code.is_none()
            {
                signoz_cli::output::emit_file(
                    path,
                    cli.output,
                    cli.raw,
                    &result.command,
                    result.data,
                    result.meta,
                )
            } else {
                emit_success(
                    cli.output,
                    cli.raw,
                    &result.command,
                    result.data,
                    result.meta,
                )
            }) && error.kind() != io::ErrorKind::BrokenPipe
            {
                emit_error(
                    cli.output,
                    cli.raw,
                    signoz_client::ErrorCode::IncompatibleResponse,
                    &format!("failed to write output: {error}"),
                    None,
                    None,
                );
                std::process::exit(7);
            }
            if let Some(code) = failure_code {
                std::process::exit(exit_code(code));
            }
            if drift {
                std::process::exit(1);
            }
        }
        Err(error) => {
            emit_error(
                cli.output,
                cli.raw,
                error.code,
                &error.message,
                error.status,
                error.hint.as_deref(),
            );
            std::process::exit(exit_code(error.code));
        }
    }
}

fn requested_output_format(arguments: &[String]) -> OutputFormat {
    if arguments.iter().any(|arg| arg == "--json") {
        return OutputFormat::Json;
    }
    for (index, argument) in arguments.iter().enumerate() {
        let value = argument.strip_prefix("--output=").or_else(|| {
            (argument == "--output")
                .then(|| arguments.get(index + 1))
                .flatten()
                .map(String::as_str)
        });
        match value {
            Some("json" | "raw") => return OutputFormat::Json,
            Some("table" | "text") => return OutputFormat::Table,
            Some("auto") => return OutputFormat::Auto,
            _ => {}
        }
    }
    OutputFormat::Auto
}
