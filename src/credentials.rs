use zeroize::Zeroizing;

mod pair;

pub struct Credentials {
    pub api_id: i32,
    pub api_hash: Zeroizing<String>,
}

impl Credentials {
    fn parse(input: &str) -> Result<Self, String> {
        let (api_id, hash) = pair::parse(input)?;
        Ok(Self {
            api_id,
            api_hash: Zeroizing::new(hash.to_owned()),
        })
    }

    // The public client never looks for user-provided application credentials.
    #[cfg(malaak_app)]
    pub fn load() -> Result<Self, String> {
        Self::parse(include_str!(env!("MALAAK_APP_FILE")))
    }

    #[cfg(not(malaak_app))]
    pub fn load() -> Result<Self, String> {
        let (Ok(id), Ok(hash)) = (
            std::env::var("TELEGRAM_API_ID"),
            std::env::var("TELEGRAM_API_HASH").map(Zeroizing::new),
        ) else {
            return Err("Compilación de desarrollo: define TELEGRAM_API_ID y TELEGRAM_API_HASH o instala la versión de Malaak con Telegram integrado.".into());
        };
        Self::parse(&Zeroizing::new(format!("{}:{}", id.trim(), hash.trim())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_one_application_pair() {
        let hash = "abcdef0123456789".repeat(2);
        let input = format!("123:{hash}\n");
        let app = Credentials::parse(&input).unwrap();
        assert_eq!(app.api_id, 123);
        assert!(app.api_hash.as_str() == hash);
        assert!(Credentials::parse(&input.repeat(2)).is_err());
        assert!(Credentials::parse("123").is_err());
    }

    #[test]
    fn invalid_input_is_rejected_without_echoing_secrets() {
        let hash = "abcdef0123456789".repeat(2);
        for (id, value) in [
            ("0", hash.clone()),
            ("2147483648", hash.clone()),
            ("123", format!("{hash}:otra")),
            ("123", "x".repeat(32)),
        ] {
            let message = Credentials::parse(&format!("{id}:{value}")).err().unwrap();
            assert!(!message.contains(&value));
        }
    }
}
