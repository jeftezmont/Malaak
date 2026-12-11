// Used both before embedding a Telegram app in a release and at runtime.
pub fn parse(input: &str) -> Result<(i32, &str), &'static str> {
    let (id, hash) = input
        .trim()
        .split_once(':')
        .ok_or("Se esperaba api_id:api_hash.")?;
    let id = id
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or("El api_id debe ser un número positivo.")?;
    if hash.len() != 32 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("El api_hash debe tener 32 caracteres hexadecimales.");
    }
    Ok((id, hash))
}
