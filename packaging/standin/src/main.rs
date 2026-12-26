//! Small stand-in for the `twb` program, used to try the setup files early.
//!
//! It accepts the same command line names as the real program:
//!   twb [--data DIR] [--port PORT] [--listen ADDR] [--no-browser] [--version]
//!
//! It serves `GET /api/v1/health` and a small page on every other path.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

const VERSION: &str = env!("TWB_BUILD_VERSION");
const DEFAULT_PORT: u16 = 8088;
const DEFAULT_LISTEN: &str = "127.0.0.1";

struct Config {
    data: PathBuf,
    port: u16,
    listen: String,
    no_browser: bool,
}

fn usage() -> String {
    format!(
        "twb {VERSION} (stand-in)\n\nUsage: twb [--data DIR] [--port PORT] [--listen ADDR] [--no-browser]\n\nOptions:\n  --data DIR       Folder for the data files\n  --port PORT      TCP port (default {DEFAULT_PORT})\n  --listen ADDR    Address to listen on (default {DEFAULT_LISTEN})\n  --no-browser     Do not open the web browser\n  --version        Print the version and exit\n  --help           Print this text and exit\n"
    )
}

fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(base) = env::var("LOCALAPPDATA") {
            return PathBuf::from(base).join("Time Will Bill").join("data");
        }
        if let Ok(base) = env::var("APPDATA") {
            return PathBuf::from(base).join("Time Will Bill").join("data");
        }
        PathBuf::from("Time Will Bill").join("data")
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Time Will Bill");
        }
        PathBuf::from("Time Will Bill")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(base) = env::var("XDG_DATA_HOME") {
            if !base.trim().is_empty() {
                return PathBuf::from(base).join("timewillbill");
            }
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("timewillbill");
        }
        PathBuf::from("timewillbill")
    }
}

enum Parsed {
    Run(Config),
    Print(String),
    Error(String),
}

fn parse_args() -> Parsed {
    let mut args = env::args().skip(1);
    let mut data: Option<PathBuf> = None;
    let mut port: u16 = DEFAULT_PORT;
    let mut listen = String::from(DEFAULT_LISTEN);
    let mut no_browser = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => match args.next() {
                Some(value) if !value.trim().is_empty() => data = Some(PathBuf::from(value)),
                _ => return Parsed::Error("--data needs a folder.".to_string()),
            },
            "--port" => match args.next() {
                Some(value) => match value.parse::<u16>() {
                    Ok(parsed) if parsed > 0 => port = parsed,
                    _ => {
                        return Parsed::Error("--port needs a number from 1 to 65535.".to_string());
                    }
                },
                None => return Parsed::Error("--port needs a number from 1 to 65535.".to_string()),
            },
            "--listen" => match args.next() {
                Some(value) if !value.trim().is_empty() => listen = value,
                _ => return Parsed::Error("--listen needs an address.".to_string()),
            },
            "--no-browser" => no_browser = true,
            "--version" | "-V" => return Parsed::Print(format!("twb {VERSION}")),
            "--help" | "-h" => return Parsed::Print(usage()),
            other => return Parsed::Error(format!("Unknown option: {other}")),
        }
    }

    Parsed::Run(Config {
        data: data.unwrap_or_else(default_data_dir),
        port,
        listen,
        no_browser,
    })
}

fn bind_address(listen: &str, port: u16) -> String {
    if listen.contains(':') && !listen.starts_with('[') {
        format!("[{listen}]:{port}")
    } else {
        format!("{listen}:{port}")
    }
}

fn open_browser(port: u16) {
    let url = format!("http://127.0.0.1:{port}/");
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", &url]);
        let _ = cmd.spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/open").arg(&url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(&url).spawn();
    }
}

fn handle_connection(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buffer = [0u8; 8192];
    let bytes = match stream.read(&mut buffer) {
        Ok(count) => count,
        Err(_) => return,
    };
    if bytes == 0 {
        return;
    }
    let request = String::from_utf8_lossy(&buffer[..bytes]);
    let first_line = request.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");

    let (status, content_type, body) = if path == "/api/v1/health" || path == "/_ready" {
        (
            "200 OK",
            "application/json",
            format!("{{\"ok\":true,\"version\":\"{VERSION}\"}}"),
        )
    } else if path.starts_with("/api/") {
        (
            "404 Not Found",
            "application/json",
            "{\"error\":\"Not found\"}".to_string(),
        )
    } else {
        (
            "200 OK",
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>Time Will Bill</title></head><body><h1>Time Will Bill</h1><p>Stand-in program, version {VERSION}.</p></body></html>"
            ),
        )
    };
    let send_body = method != "HEAD";
    let response_head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(response_head.as_bytes());
    if send_body {
        let _ = stream.write_all(body.as_bytes());
    }
    let _ = stream.flush();
}

fn main() {
    let config = match parse_args() {
        Parsed::Run(config) => config,
        Parsed::Print(text) => {
            println!("{text}");
            return;
        }
        Parsed::Error(message) => {
            eprintln!("twb: {message}");
            eprintln!("{}", usage());
            std::process::exit(2);
        }
    };

    if let Err(error) = fs::create_dir_all(&config.data) {
        eprintln!(
            "twb: cannot make the data folder {}: {error}",
            config.data.display()
        );
        std::process::exit(1);
    }

    let address = bind_address(&config.listen, config.port);
    let listener = match TcpListener::bind(&address) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("twb: cannot listen on {address}: {error}");
            std::process::exit(1);
        }
    };

    println!(
        "twb {VERSION} listening on http://{address} (data: {})",
        config.data.display()
    );
    let _ = std::io::stdout().flush();

    if !config.no_browser {
        let port = config.port;
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            open_browser(port);
        });
    }

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                thread::spawn(move || handle_connection(stream));
            }
            Err(error) => {
                eprintln!("twb: connection error: {error}");
            }
        }
    }
}
