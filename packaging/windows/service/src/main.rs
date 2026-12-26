//! Tiny Windows service host for `twb`.
//!
//! It reads `service.json` next to this program:
//!   { "twb": "C:\\...\\twb.exe", "data": "C:\\...", "port": 8088, "listen": "127.0.0.1" }
//!
//! The service starts `twb` without a window, stops it when Windows stops the
//! service, and exits with an error when `twb` stops by itself, so the
//! Windows service failure actions start it again.

#[cfg(not(windows))]
compile_error!("twb-service is only for Windows.");

#[cfg(windows)]
mod service {
    use std::ffi::c_void;
    use std::fs;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    type Dword = u32;
    type Bool = i32;
    type Handle = *mut c_void;
    type Lpcwstr = *const u16;

    const SERVICE_NAME: &str = "TimeWillBill";

    const SERVICE_WIN32_OWN_PROCESS: Dword = 0x0000_0010;
    const SERVICE_STOPPED: Dword = 0x0000_0001;
    const SERVICE_START_PENDING: Dword = 0x0000_0002;
    const SERVICE_STOP_PENDING: Dword = 0x0000_0003;
    const SERVICE_RUNNING: Dword = 0x0000_0004;
    const SERVICE_ACCEPT_STOP: Dword = 0x0000_0001;
    const SERVICE_ACCEPT_SHUTDOWN: Dword = 0x0000_0004;
    const SERVICE_CONTROL_STOP: Dword = 0x0000_0001;
    const SERVICE_CONTROL_INTERROGATE: Dword = 0x0000_0004;
    const SERVICE_CONTROL_SHUTDOWN: Dword = 0x0000_0005;
    const NO_ERROR: Dword = 0;
    const ERROR_SERVICE_SPECIFIC_ERROR: Dword = 1066;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[repr(C)]
    struct ServiceStatus {
        service_type: Dword,
        current_state: Dword,
        controls_accepted: Dword,
        win32_exit_code: Dword,
        service_specific_exit_code: Dword,
        check_point: Dword,
        wait_hint: Dword,
    }

    #[repr(C)]
    struct ServiceTableEntryW {
        service_name: Lpcwstr,
        service_proc: Option<unsafe extern "system" fn(Dword, *mut *mut u16)>,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn StartServiceCtrlDispatcherW(table: *const ServiceTableEntryW) -> Bool;
        fn RegisterServiceCtrlHandlerExW(
            service_name: Lpcwstr,
            handler: Option<
                unsafe extern "system" fn(Dword, Dword, *mut c_void, *mut c_void) -> Dword,
            >,
            context: *mut c_void,
        ) -> Handle;
        fn SetServiceStatus(handle: Handle, status: *mut ServiceStatus) -> Bool;
    }

    static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
    static LAST_STATE: AtomicU32 = AtomicU32::new(SERVICE_START_PENDING);
    static CHILD: Mutex<Option<Child>> = Mutex::new(None);
    static STATUS_HANDLE: Mutex<Option<usize>> = Mutex::new(None);

    struct Config {
        twb: PathBuf,
        data: PathBuf,
        port: u16,
        listen: String,
    }

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn publish_status(
        state: Dword,
        win32_exit_code: Dword,
        specific_exit_code: Dword,
        wait_hint: Dword,
    ) {
        LAST_STATE.store(state, Ordering::SeqCst);
        let controls = if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        };
        let status = ServiceStatus {
            service_type: SERVICE_WIN32_OWN_PROCESS,
            current_state: state,
            controls_accepted: controls,
            win32_exit_code,
            service_specific_exit_code: specific_exit_code,
            check_point: 0,
            wait_hint,
        };
        if let Ok(guard) = STATUS_HANDLE.lock()
            && let Some(handle) = *guard
        {
            unsafe {
                SetServiceStatus(handle as Handle, &status as *const _ as *mut ServiceStatus);
            }
        }
    }

    fn stop_child() {
        if let Ok(mut guard) = CHILD.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    unsafe extern "system" fn handler(
        control: Dword,
        _event_type: Dword,
        _event_data: *mut c_void,
        _context: *mut c_void,
    ) -> Dword {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                publish_status(SERVICE_STOP_PENDING, NO_ERROR, 0, 5000);
                STOP_REQUESTED.store(true, Ordering::SeqCst);
            }
            SERVICE_CONTROL_INTERROGATE => {
                let state = LAST_STATE.load(Ordering::SeqCst);
                publish_status(state, NO_ERROR, 0, 0);
            }
            _ => {}
        }
        NO_ERROR
    }

    fn json_string(text: &str, key: &str) -> Option<String> {
        let needle = format!("\"{key}\"");
        let start = text.find(&needle)?;
        let rest = &text[start + needle.len()..];
        let colon = rest.find(':')?;
        let mut chars = rest[colon + 1..].trim_start().chars();
        if chars.next()? != '"' {
            return None;
        }
        let mut value = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => return Some(value),
                '\\' => match chars.next()? {
                    '\\' => value.push('\\'),
                    '"' => value.push('"'),
                    'n' => value.push('\n'),
                    'r' => value.push('\r'),
                    't' => value.push('\t'),
                    other => value.push(other),
                },
                other => value.push(other),
            }
        }
        None
    }

    fn json_u16(text: &str, key: &str) -> Option<u16> {
        let needle = format!("\"{key}\"");
        let start = text.find(&needle)?;
        let rest = &text[start + needle.len()..];
        let colon = rest.find(':')?;
        let digits: String = rest[colon + 1..]
            .trim_start()
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        digits.parse::<u16>().ok().filter(|value| *value > 0)
    }

    fn read_config() -> Result<Config, String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let folder = exe
            .parent()
            .ok_or_else(|| "the service program has no folder".to_string())?;
        let config_path = folder.join("service.json");
        let text = fs::read_to_string(&config_path)
            .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
        let twb = json_string(&text, "twb").ok_or_else(|| "service.json has no twb".to_string())?;
        let data =
            json_string(&text, "data").ok_or_else(|| "service.json has no data".to_string())?;
        let port = json_u16(&text, "port").ok_or_else(|| "service.json has no port".to_string())?;
        let listen = json_string(&text, "listen").unwrap_or_else(|| "127.0.0.1".to_string());
        Ok(Config {
            twb: PathBuf::from(twb),
            data: PathBuf::from(data),
            port,
            listen,
        })
    }

    fn spawn_child(config: &Config) -> Result<Child, String> {
        let mut command = Command::new(&config.twb);
        command
            .arg("--data")
            .arg(&config.data)
            .arg("--port")
            .arg(config.port.to_string())
            .arg("--listen")
            .arg(&config.listen)
            .arg("--no-browser")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(folder) = Path::new(&config.twb).parent() {
            command.current_dir(folder);
        }
        command.spawn().map_err(|error| error.to_string())
    }

    fn stop_requested() -> bool {
        STOP_REQUESTED.load(Ordering::SeqCst)
    }

    fn wait_or_stop(seconds: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            if stop_requested() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        stop_requested()
    }

    fn run_loop(config: &Config) {
        let delays = [10u64, 30, 60];
        let mut restart_count = 0usize;
        let mut spawned_at = Instant::now();
        loop {
            if stop_requested() {
                stop_child();
                publish_status(SERVICE_STOPPED, NO_ERROR, 0, 0);
                return;
            }
            let child_exited = match CHILD.lock() {
                Ok(mut guard) => match guard.as_mut() {
                    Some(child) => match child.try_wait() {
                        Ok(Some(_)) => true,
                        Ok(None) => false,
                        Err(_) => true,
                    },
                    None => true,
                },
                Err(_) => true,
            };
            if child_exited {
                if let Ok(mut guard) = CHILD.lock() {
                    *guard = None;
                }
                if stop_requested() {
                    publish_status(SERVICE_STOPPED, NO_ERROR, 0, 0);
                    return;
                }
                let delay = delays[restart_count.min(delays.len() - 1)];
                restart_count += 1;
                if wait_or_stop(delay) {
                    publish_status(SERVICE_STOPPED, NO_ERROR, 0, 0);
                    return;
                }
                match spawn_child(config) {
                    Ok(child) => {
                        if let Ok(mut guard) = CHILD.lock() {
                            *guard = Some(child);
                        }
                        spawned_at = Instant::now();
                    }
                    Err(_) => {
                        if let Ok(mut guard) = CHILD.lock() {
                            *guard = None;
                        }
                    }
                }
                continue;
            }
            if restart_count > 0 && spawned_at.elapsed() >= Duration::from_secs(120) {
                restart_count = 0;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    unsafe extern "system" fn service_main(_argc: Dword, _argv: *mut *mut u16) {
        let name = to_wide(SERVICE_NAME);
        let handle = unsafe {
            RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(handler), std::ptr::null_mut())
        };
        if handle.is_null() {
            std::process::exit(1);
        }
        if let Ok(mut guard) = STATUS_HANDLE.lock() {
            *guard = Some(handle as usize);
        }
        publish_status(SERVICE_START_PENDING, NO_ERROR, 0, 10000);
        match read_config() {
            Ok(config) => {
                match spawn_child(&config) {
                    Ok(child) => {
                        if let Ok(mut guard) = CHILD.lock() {
                            *guard = Some(child);
                        }
                    }
                    Err(error) => {
                        eprintln!("twb-service: cannot start twb: {error}");
                    }
                }
                publish_status(SERVICE_RUNNING, NO_ERROR, 0, 0);
                run_loop(&config);
            }
            Err(error) => {
                eprintln!("twb-service: {error}");
                publish_status(SERVICE_STOPPED, ERROR_SERVICE_SPECIFIC_ERROR, 1, 0);
                std::process::exit(1);
            }
        }
    }

    pub fn run() {
        let name = to_wide(SERVICE_NAME);
        let table = [
            ServiceTableEntryW {
                service_name: name.as_ptr(),
                service_proc: Some(service_main),
            },
            ServiceTableEntryW {
                service_name: std::ptr::null(),
                service_proc: None,
            },
        ];
        let connected = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
        if connected == 0 {
            eprintln!("twb-service: run this program as a Windows service.");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn main() {
    service::run();
}
