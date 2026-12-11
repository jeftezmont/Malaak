use qrcode::{Color, EcLevel, QrCode};
use serde_json::{Value, json};
use zeroize::Zeroizing;

/// One cell contains two square modules. Keep four white modules on every edge.
pub struct LoginCode {
    pub cells: String,
    pub width: u16,
    pub height: u16,
}

impl LoginCode {
    pub fn from_link(link: &str) -> Option<Self> {
        let token = link.strip_prefix("tg://login?token=")?;
        if token.is_empty()
            || token.len() > 512
            || !token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'='))
        {
            return None;
        }
        let code = QrCode::with_error_correction_level(link.as_bytes(), EcLevel::M).ok()?;
        let dimension = code.width();
        let width = dimension + 8;
        let dark = |x: usize, y: usize| {
            (4..dimension + 4).contains(&x)
                && (4..dimension + 4).contains(&y)
                && code[(x - 4, y - 4)] == Color::Dark
        };
        let mut rows = Vec::new();
        for y in (0..width).step_by(2) {
            let row = (0..width)
                .map(|x| match (dark(x, y), dark(x, y + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                })
                .collect::<String>();
            rows.push(row);
        }
        Some(Self {
            width: width as u16,
            height: rows.len() as u16,
            cells: rows.join("\n"),
        })
    }
}

pub enum Phase {
    Starting,
    WaitingQr,
    Scan(LoginCode),
    Password { checking: bool },
    Ready,
    Failed { retry_qr: bool },
    Closed,
}

pub struct Auth {
    pub phase: Phase,
    pub note: String,
    pub secret: Zeroizing<String>,
}

impl Auth {
    pub fn new() -> Self {
        Self {
            phase: Phase::Starting,
            note: "Conectando con Telegram…".into(),
            secret: Default::default(),
        }
    }
    fn request_qr(&mut self) -> Value {
        self.phase = Phase::WaitingQr;
        self.note = "Solicitando un código QR a Telegram…".into();
        json!({"@type":"requestQrCodeAuthentication", "other_user_ids":[], "@extra":"qr"})
    }
    pub fn retry(&mut self) -> Option<Value> {
        matches!(self.phase, Phase::Failed { retry_qr: true }).then(|| self.request_qr())
    }
    pub fn transition(&mut self, state: &Value) -> Option<Value> {
        self.secret = Default::default();
        self.note.clear();
        match state["@type"].as_str()? {
            "authorizationStateWaitTdlibParameters" => {
                self.phase = Phase::Starting;
                self.note = "Abriendo la sesión local…".into();
                return Some(json!({"@type":"setTdlibParameters", "@extra":"parameters"}));
            }
            "authorizationStateWaitPhoneNumber" => return Some(self.request_qr()),
            "authorizationStateWaitOtherDeviceConfirmation" => {
                if let Some(code) = state["link"].as_str().and_then(LoginCode::from_link) {
                    self.phase = Phase::Scan(code);
                } else {
                    self.phase = Phase::Failed { retry_qr: false };
                    self.note =
                        "Telegram envió un enlace QR no válido. Vuelve a abrir Malaak.".into();
                }
            }
            "authorizationStateWaitPassword" => {
                self.phase = Phase::Password { checking: false };
                self.note = "Introduce tu contraseña de verificación en dos pasos.".into();
            }
            "authorizationStateReady" => self.phase = Phase::Ready,
            "authorizationStateLoggingOut"
            | "authorizationStateClosing"
            | "authorizationStateClosed" => {
                self.phase = Phase::Closed;
                self.note = "Sesión cerrada. Pulsa q para salir.".into();
            }
            _ => {
                self.phase = Phase::Failed { retry_qr: false };
                self.note = "Telegram requiere otro método de verificación. Revisa tu cuenta en la aplicación móvil.".into();
            }
        }
        None
    }
    pub fn submit_password(&mut self) -> Option<Value> {
        if !matches!(self.phase, Phase::Password { checking: false }) || self.secret.is_empty() {
            return None;
        }
        self.phase = Phase::Password { checking: true };
        self.note = "Comprobando la contraseña…".into();
        let secret = std::mem::take(&mut self.secret);
        Some(
            json!({"@type":"checkAuthenticationPassword", "password":secret.as_str(), "@extra":"password"}),
        )
    }
    pub fn error(&mut self, request: &str, error: &Value) {
        let busy = error["code"] == 429;
        match request {
            "password" if matches!(self.phase, Phase::Password { .. }) => {
                self.phase = Phase::Password { checking: false };
                self.note = if busy {
                    "Demasiados intentos. Espera antes de volver a probar."
                } else if error["message"] == "PASSWORD_HASH_INVALID" {
                    "Contraseña incorrecta. Inténtalo de nuevo."
                } else {
                    "No se pudo verificar la contraseña. Vuelve a intentarlo."
                }
                .into();
            }
            "qr" if matches!(self.phase, Phase::WaitingQr) => {
                let bad_keys = matches!(
                    error["message"].as_str(),
                    Some("API_ID_INVALID" | "API_ID_PUBLISHED_FLOOD")
                );
                self.phase = Phase::Failed {
                    retry_qr: !bad_keys,
                };
                self.note = if bad_keys {
                    "Telegram rechazó esta versión de Malaak. Actualiza la aplicación y vuelve a intentarlo."
                } else if busy {
                    "Demasiados intentos. Espera y pulsa r para reintentar."
                } else {
                    "No se pudo obtener el QR. Revisa la conexión y pulsa r."
                }
                .into();
            }
            "parameters" if !matches!(self.phase, Phase::Ready) => {
                self.phase = Phase::Failed { retry_qr: false };
                self.note = "No se pudo abrir la sesión. Comprueba que puedes escribir en el directorio de datos de Malaak.".into();
            }
            _ => {}
        }
    }
}
