use std::io::Write as _;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // Run as `ssh` through an action's trail; see the app's `main`.
    if let Some((first, args)) = argv.split_first()
        && coral_core::relay::invoked_as_ssh(first)
    {
        return ExitCode::from(u8::try_from(coral_core::relay::run(args)).unwrap_or(255));
    }
    // ssh runs this binary with the prompt as its one argument, and reads the reply on stdout.
    if let Some(prompt) = coral_core::hostkey::prompt_in(&argv) {
        return askpass(&prompt);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CORAL_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let json = argv.iter().any(|a| a == "--json");

    let helper = argv.iter().any(|a| a == "credential-helper");
    let rendered = coral_cli::run(argv).await;

    // git reads this output as the credential protocol; an extra newline after an empty
    // response is not what "I have nothing" looks like.
    if helper {
        let mut out = std::io::stdout().lock();
        let _ = out
            .write_all(rendered.text.as_bytes())
            .and_then(|()| out.flush());
        return rendered.code;
    }

    let text = if json {
        serde_json::to_string_pretty(&rendered.json).unwrap_or_default()
    } else {
        rendered.text
    };

    // Rust masks SIGPIPE, so writing to a closed reader — `coral graph | head` — surfaces as
    // an error that `println!` would panic on. Ending quietly is what every other CLI does.
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => rendered.code,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(coral_cli::output::exit::GIT),
    }
}

fn askpass(prompt: &str) -> ExitCode {
    use coral_core::hostkey::Answer;
    match coral_core::hostkey::answer(prompt) {
        Answer::Accept(fingerprint) => println!("{fingerprint}"),
        Answer::Decline { report } => {
            eprintln!("{report}");
            println!("no");
        }
        Answer::NotOurs => return ExitCode::FAILURE,
    }
    ExitCode::SUCCESS
}
