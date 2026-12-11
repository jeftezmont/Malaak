# Distribuir Malaak

Para probar el cliente sin preparar una distribución, sigue las [instrucciones de desarrollo](../README.md#compilar-desde-el-código-fuente).

## Configurar la aplicación de Telegram

Usa el `api_id` y el `api_hash` de una aplicación registrada para este cliente en [my.telegram.org/apps](https://my.telegram.org/apps). El par identifica a la aplicación y puede extraerse de los binarios distribuidos. Cada usuario autoriza su cuenta por QR.

```sh
python3 scripts/configure-telegram.py
sh scripts/install.sh
```

El primer comando pide los dos valores sin mostrarlos y crea `~/.config/malaak/telegram-app` con permisos `0600`. El segundo compila con ese archivo e instala `~/.local/bin/malaak` y las bibliotecas en `~/.local/lib/malaak`. Para usar otro archivo, define `MALAAK_APP_FILE` con la ruta a un archivo de una sola línea `api_id:api_hash`. Cargo rechaza un par inválido.

## Firmar y notarizar desde la terminal

En un Mac con Apple Silicon y Xcode, ejecuta desde la raíz del proyecto:

```sh
python3 scripts/package-macos.py --test   # Apple Development, URL local
python3 scripts/package-macos.py          # Developer ID Application y notarización
```

La prueba genera `target/homebrew-test/` sin enviar el paquete a Apple. Para distribuir, el script usa una identidad **Developer ID Application** local si existe. En su defecto, crea el archivo de Xcode con **Apple Development** y ejecuta `xcodebuild -exportArchive` con firma automática `developer-id`. Esta vía necesita una cuenta de Xcode autorizada para la firma gestionada del equipo. Si hay varias identidades locales, selecciona una con `MALAAK_SIGN_IDENTITY`.

`notarytool` usa `ASC_KEY_ID`, `ASC_ISSUER_ID` y `~/.appstoreconnect/private_keys/AuthKey_<ID>.p8` o el perfil `MALAAK_NOTARY_PROFILE`. El script verifica las firmas de Malaak, TDLib y OpenSSL, calcula la versión mínima de macOS y envía el paquete a Apple.

Tras la aceptación, adjunta el comprobante a `Malaak.app`, valida el paquete con Gatekeeper y genera el ZIP final y `target/homebrew/Casks/malaak.rb` con su SHA-256. Homebrew enlaza el ejecutable de la terminal desde el paquete firmado.

## Publicar la versión X.Y.Z

1. Sube el ZIP sin modificar a una release con la etiqueta `malaak-vX.Y.Z` de `jeftezmont/homebrew-tap` (o el repositorio configurado al compilar en `MALAAK_RELEASE_REPO`).
2. Copia `target/homebrew/Casks/malaak.rb` en `Casks/malaak.rb` del tap y publica ese cambio.
3. Instala con `brew install --cask jeftezmont/tap/malaak` y comprueba la versión con `"$(brew --prefix)/bin/malaak" --version` para distinguirla de una instalación local en `~/.local/bin`.
