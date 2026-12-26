//! Launcher for the macOS app bundle.
//!
//! With `--background`, it starts `twb` and becomes `twb` (for the LaunchAgent).
//! Without it, it starts `twb` in the background when needed, then opens the
//! browser at the setup link in `setup.link` when the first setup is open, else
//! at http://127.0.0.1:8088/.

use std::env;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

const PORT: u16 = 8088;
const LISTEN: &str = "127.0.0.1";

fn data_dir() -> PathBuf {
    match env::var("HOME") {
        Ok(home) if !home.trim().is_empty() => PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Time Will Bill"),
        _ => PathBuf::from("Time Will Bill"),
    }
}

fn twb_path() -> PathBuf {
    match env::current_exe() {
        Ok(exe) => match exe.parent() {
            Some(folder) => folder.join("twb"),
            None => PathBuf::from("twb"),
        },
        Err(_) => PathBuf::from("twb"),
    }
}

/// The link for the first setup: `setup.link` in the data folder, when there is one.
fn setup_link(data: &PathBuf) -> Option<String> {
    let text = std::fs::read_to_string(data.join("setup.link")).ok()?;
    let link = text.trim();
    if link.is_empty() {
        None
    } else {
        Some(link.to_owned())
    }
}

/// What the browser opens: the setup link of an open first setup, else the start page.
fn open_url(data: &PathBuf) -> String {
    setup_link(data).unwrap_or_else(|| format!("http://127.0.0.1:{PORT}/"))
}

fn health_ok() -> bool {
    let mut stream = match TcpStream::connect(("127.0.0.1", PORT)) {
        Ok(stream) => stream,
        Err(_) => return false,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let request = format!(
        "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut buffer = [0u8; 256];
    match stream.read(&mut buffer) {
        Ok(count) => String::from_utf8_lossy(&buffer[..count]).starts_with("HTTP/1.1 200"),
        Err(_) => false,
    }
}

fn twb_command(twb: &PathBuf, data: &PathBuf) -> Command {
    let mut command = Command::new(twb);
    command
        .arg("--data")
        .arg(data)
        .arg("--port")
        .arg(PORT.to_string())
        .arg("--listen")
        .arg(LISTEN)
        .arg("--no-browser");
    command
}

#[cfg(unix)]
fn run_background(twb: &PathBuf, data: &PathBuf) {
    let mut command = twb_command(twb, data);
    use std::os::unix::process::CommandExt;
    let error = command.exec();
    eprintln!("Time Will Bill cannot start {}: {error}", twb.display());
    std::process::exit(1);
}

#[cfg(not(unix))]
fn run_background(_twb: &PathBuf, _data: &PathBuf) {
    // The package is for macOS only; the test build on Windows needs this to compile.
}

fn main() {
    let background = env::args().skip(1).any(|arg| arg == "--background");
    let data = data_dir();
    let twb = twb_path();

    if background {
        run_background(&twb, &data);
    }

    if !health_ok() {
        let mut command = twb_command(&twb, &data);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Err(error) = command.spawn() {
            eprintln!("Time Will Bill cannot start {}: {error}", twb.display());
            std::process::exit(1);
        }
        let start = Instant::now();
        let mut ready = false;
        while start.elapsed() < Duration::from_secs(30) {
            if health_ok() {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        if !ready {
            eprintln!("Time Will Bill did not answer on http://127.0.0.1:{PORT}/");
            std::process::exit(1);
        }
    }

    let url = open_url(&data);
    match Command::new("/usr/bin/open").arg(&url).status() {
        Ok(_) => {}
        Err(error) => {
            eprintln!("Cannot open the browser: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_opens_the_setup_link_when_there_is_one() {
        let dir = std::env::temp_dir().join(format!("twb-launcher-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            open_url(&dir),
            format!("http://127.0.0.1:{PORT}/"),
            "no first setup open"
        );
        std::fs::write(
            dir.join("setup.link"),
            "https://office.example.com/setup#code=abc\n",
        )
        .unwrap();
        assert_eq!(open_url(&dir), "https://office.example.com/setup#code=abc");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
