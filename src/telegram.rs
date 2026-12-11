use crate::credentials::Credentials;
use directories::ProjectDirs;
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_double, c_int};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zeroize::Zeroize;

unsafe extern "C" {
    fn td_create_client_id() -> c_int;
    fn td_send(id: c_int, json: *const c_char);
    fn td_receive(timeout: c_double) -> *const c_char;
    fn td_execute(json: *const c_char) -> *const c_char;
}

pub struct Telegram {
    id: c_int,
    credentials: Credentials,
    directory: PathBuf,
    _lock: File,
    closed: bool,
}

const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);

fn lock_session(lock: &File) -> Result<(), String> {
    // On a quick restart, the previous process can still be flushing TDLib.
    let deadline = Instant::now() + CLOSE_TIMEOUT;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::Error(e)) => return Err(format!("Bloqueo de sesión: {e}")),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => {
                return Err("Ya hay una sesión de Malaak abierta. Pulsa Ctrl+C en la otra terminal y vuelve a intentarlo.".into());
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

impl Telegram {
    pub fn connect() -> Result<Self, String> {
        let credentials = Credentials::load()?;
        let directory = std::env::var_os("MALAAK_DATA_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| ProjectDirs::from("", "", "Malaak").map(|p| p.data_local_dir().to_owned()))
            .ok_or("No se encontró el directorio de datos. Define MALAAK_DATA_DIR.")?;
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        // Create TDLib's private subdirectories ourselves even when the parent already exists.
        for path in [directory.join("db"), directory.join("files")] {
            builder
                .recursive(true)
                .create(path)
                .map_err(|e| format!("Directorio de sesión: {e}"))?;
        }
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("malaak.lock"))
            .map_err(|e| format!("Archivo de sesión: {e}"))?;
        lock_session(&lock)?;
        // The literals live for the entire synchronous call. Never log tokens or requests.
        let id = unsafe {
            td_execute(c"{\"@type\":\"setLogVerbosityLevel\",\"new_verbosity_level\":0}".as_ptr());
            td_execute(
                c"{\"@type\":\"setLogStream\",\"log_stream\":{\"@type\":\"logStreamEmpty\"}}"
                    .as_ptr(),
            );
            td_create_client_id()
        };
        let client = Self {
            id,
            credentials,
            directory,
            _lock: lock,
            closed: false,
        };
        // TDLib begins emitting authorization updates after the first request.
        client.send(json!({"@type":"getOption", "name":"version", "@extra":"boot"}));
        Ok(client)
    }

    pub fn send(&self, mut request: Value) {
        if request["@type"] == "setTdlibParameters" {
            request = json!({
                "@type":"setTdlibParameters", "@extra":"parameters",
                "api_id":self.credentials.api_id, "api_hash":self.credentials.api_hash.as_str(), "use_test_dc":false,
                "database_directory":self.directory.join("db"), "files_directory":self.directory.join("files"),
                "use_file_database":true, "use_chat_info_database":true, "use_message_database":true,
                "use_secret_chats":false, "database_encryption_key":"",
                "system_language_code":"es", "device_model":"Malaak", "system_version":std::env::consts::OS,
                "application_version":env!("CARGO_PKG_VERSION")
            });
        }
        // JSON escapes interior NULs; td_send consumes the buffer during the call.
        let serialized = CString::new(request.to_string()).expect("valid JSON");
        unsafe { td_send(self.id, serialized.as_ptr()) };
        serialized.into_bytes_with_nul().zeroize();
        for field in ["api_hash", "password"] {
            if let Some(Value::String(secret)) = request.get_mut(field) {
                secret.zeroize();
            }
        }
    }

    pub fn receive(&mut self, timeout: f64) -> Option<Value> {
        // Only this event loop calls td_receive. Parse before the next TDLib call
        // on this thread can invalidate the library-owned C string.
        let raw = unsafe { td_receive(timeout) };
        if raw.is_null() {
            return None;
        }
        let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
        let event: Value = serde_json::from_slice(bytes).ok()?;
        if event["authorization_state"]["@type"] == "authorizationStateClosed" {
            self.closed = true;
        }
        Some(event)
    }
}

impl Drop for Telegram {
    fn drop(&mut self) {
        if self.closed {
            return;
        }
        self.send(json!({"@type":"close"}));
        let deadline = Instant::now() + CLOSE_TIMEOUT;
        while !self.closed && Instant::now() < deadline {
            self.receive(0.05);
        }
    }
}
