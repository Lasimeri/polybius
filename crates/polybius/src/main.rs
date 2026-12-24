//! `polybius`: entry point of the Rust port of ZCodium.
//!
//! Until the CLI crate is ported (wave 5) this binary carries only the coordinator's
//! verification commands, which exercise the foundation crates against real targets:
//!
//! - `polybius __probe-http <url>`: one GET through `zc-net`; prints status, headers and size.
//! - `polybius __probe-chat <base-url> <model> <prompt>`: one streamed chat completion
//!   (OpenAI chat-completions wire format) through `zc-net`'s client and SSE parser; prints
//!   the text as it arrives, then time to first token, event count and total time.
//! - `polybius -p PROMPT`: one prompt without a screen, the original's headless mode (`zc_cli`,
//!   the port of its command line).
//! - `polybius hooks trust ...`: the original's command that shows, grants and revokes the trust in
//!   a project's hooks (`zc_cli` too).
//! - `polybius skills ...` and `polybius commands ...`: the original's lists of the skills and the
//!   custom commands (`zc_cli` too).
//! - `polybius plugins ...` or `polybius plugin ...`: the original's command that lists, installs,
//!   switches and checks plugins and their marketplaces (`zc_cli` too).
//! - `polybius chat`: the chat screen: the agent loop and tools of ZCodium over the
//!   OpenAI chat-completions wire format (see `chat.rs`).
//! - `polybius __demo-term`: a full-screen frame drawn with `zc-term` (see `demo_term.rs`).

use polybius::{chat, demo_term};

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use zc_net::client::{Client, ClientOptions};
use zc_net::fetch::{FetchRequest, fetch};
use zc_net::sse::SseStream;
use zc_rt::CancelToken;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let original_command = args.first().is_some_and(|first| {
        matches!(
            first.as_str(),
            "hooks" | "commands" | "skills" | "plugin" | "plugins"
        )
    });
    if original_command || is_prompt_mode(&args) {
        return original_command_line(args);
    }
    let outcome = match args.first().map(String::as_str) {
        Some("__probe-http") if args.len() == 2 => probe_http(&args[1]),
        Some("__probe-chat") if args.len() == 4 => probe_chat(&args[1], &args[2], &args[3]),
        Some("chat") => chat::parse_args(&args[1..], |name| std::env::var(name).ok())
            .and_then(chat::run)
            .map(|summary| println!("{summary}")),
        Some("__demo-term") if args.len() == 1 => {
            demo_term::run(std::time::Duration::from_secs(20)).map(|summary| println!("{summary}"))
        }
        Some("--version" | "-v") => {
            println!("polybius {} (Rust port of ZCodium: the chat screen with ZCodium's agent loop and tools)", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err("usage: polybius chat [options] | --version | __probe-http <url> | __probe-chat <base-url> <model> <prompt> | __demo-term".to_string()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("polybius: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Whether the command line asks for the original's headless prompt mode: it starts with an
/// option (no subcommand of this program does, except `--version` and `-v`) and one option
/// before `--` is `--prompt` or a short group with `p`.
fn is_prompt_mode(args: &[String]) -> bool {
    args.first().is_some_and(|first| first.starts_with('-'))
        && args.iter().take_while(|arg| *arg != "--").any(|arg| {
            arg == "--prompt"
                || arg.starts_with("--prompt=")
                || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('p'))
        })
}

/// The original's command line (`zc_cli`), with the bundled provider release.
fn original_command_line(argv: Vec<String>) -> ExitCode {
    let home =
        zc_libs::fsx::home_dir().map_or_else(|| "/".to_string(), |home| home.display().to_string());
    let status = zc_cli::main_::main_(zc_cli::main_::CliMainInput {
        argv,
        env: zc_shared::port_env::process_env(),
        home,
        bundled_release: polybius::chat_config::BUNDLED_BUILTIN_RELEASE.to_string(),
    });
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}

/// One GET; prints what came back and how long each phase took.
fn probe_http(url: &str) -> Result<(), String> {
    let client = Client::new(ClientOptions::default());
    let cancel = CancelToken::new();
    let started = Instant::now();
    let response = fetch(&client, FetchRequest::get(url), &cancel)
        .map_err(|err| format!("request failed: {err}"))?;
    let head_ms = started.elapsed().as_millis();
    println!("status {} from {}", response.status, response.url);
    for (name, value) in response.headers.iter().take(8) {
        println!("  {name}: {value}");
    }
    let bytes = response
        .bytes()
        .map_err(|err| format!("body failed: {err}"))?;
    let preview: String = String::from_utf8_lossy(&bytes).chars().take(160).collect();
    println!(
        "body {} bytes; response head after {head_ms} ms, complete after {} ms",
        bytes.len(),
        started.elapsed().as_millis()
    );
    println!("starts: {}", preview.replace('\n', " "));
    Ok(())
}

/// One streamed chat completion against an OpenAI-compatible endpoint.
fn probe_chat(base_url: &str, model: &str, prompt: &str) -> Result<(), String> {
    let client = Client::new(ClientOptions::default());
    let cancel = CancelToken::new();
    let body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": prompt }],
        "stream": true,
        "stream_options": { "include_usage": true },
        "max_completion_tokens": 96,
    });
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let started = Instant::now();
    let request = FetchRequest::post(&url, zc_net::fetch::FetchBody::Text(body.to_string()))
        .header("content-type", "application/json")
        .header("accept", "text/event-stream");
    let response =
        fetch(&client, request, &cancel).map_err(|err| format!("request failed: {err}"))?;
    let head_ms = started.elapsed().as_millis();
    if response.status != 200 {
        let status = response.status;
        let text = response.text().unwrap_or_default();
        return Err(format!(
            "status {status}: {}",
            text.chars().take(300).collect::<String>()
        ));
    }
    let mut stream = SseStream::new(response.into_body());
    let (mut events, mut text_chars, mut first_ms, mut usage) = (0usize, 0usize, None, None);
    let stdout = std::io::stdout();
    while let Some(event) = stream
        .next(&cancel)
        .map_err(|err| format!("stream failed: {err}"))?
    {
        events += 1;
        if event.data == "[DONE]" {
            break;
        }
        let Ok(chunk) = serde_json::from_str::<serde_json::Value>(&event.data) else {
            return Err(format!(
                "event {events} is not JSON: {}",
                event.data.chars().take(120).collect::<String>()
            ));
        };
        if let Some(found) = chunk.get("usage").filter(|usage| !usage.is_null()) {
            usage = Some(found.clone());
        }
        let delta = &chunk["choices"][0]["delta"];
        for key in ["reasoning_content", "content"] {
            if let Some(piece) = delta[key].as_str().filter(|piece| !piece.is_empty()) {
                first_ms.get_or_insert(started.elapsed().as_millis());
                text_chars += piece.chars().count();
                let mut out = stdout.lock();
                let _ = out.write_all(piece.as_bytes());
                let _ = out.flush();
            }
        }
    }
    println!();
    println!(
        "events {events}, text chars {text_chars}, response head {head_ms} ms, first token {} ms, total {} ms",
        first_ms.map_or("none".to_string(), |ms| ms.to_string()),
        started.elapsed().as_millis()
    );
    println!(
        "usage: {}",
        usage.map_or("not reported".to_string(), |usage| usage.to_string())
    );
    Ok(())
}
