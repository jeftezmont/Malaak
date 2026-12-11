# Malaak

**Telegram en tu terminal, en español.** Lee conversaciones, responde menciones y envía fotos con el teclado. Malaak es un cliente no oficial escrito en Rust con [OpenTUI](https://github.com/anomalyco/opentui) y [TDLib](https://github.com/tdlib/td).

![Malaak en modo demo: lista de chats, historial de Diseño y una respuesta a Ana en el editor](docs/demo.png)

Si solo tienes un minuto para responder, pulsa `Tab` para pasar de **Todos los chats** a **Pendientes**. Ahí verás los mensajes privados sin leer (`●`) y las menciones pendientes (`@`). Abre un chat con `Enter` o pulsa `r` para responder. Después de enviar, el cursor sigue en el editor.

[Instalación](#instalación) · [Cómo funciona](#cómo-funciona) · [Teclado](#teclado) · [Compilar](#compilar-desde-el-código-fuente)

## Instalación

Para **Mac con Apple Silicon y macOS 26 o posterior**, instala Malaak desde el [tap de Homebrew](https://github.com/jeftezmont/homebrew-tap):

```sh
brew install --cask jeftezmont/tap/malaak
malaak
```

Para actualizar, ejecuta `brew upgrade --cask jeftezmont/tap/malaak`. Los [paquetes publicados](https://github.com/jeftezmont/homebrew-tap/releases) incluyen la firma Developer ID y la notarización de Apple.

### Vincular Telegram

En el móvil, abre **Telegram → Ajustes → Dispositivos → Vincular dispositivo** y escanea el QR de la terminal. Si tienes verificación en dos pasos, escribe tu contraseña de Telegram en el campo oculto. Cada persona vincula su propia cuenta. El paquete de Homebrew ya incluye la configuración de la aplicación.

### Uso diario

```sh
malaak              # Abrir Todos los chats
malaak -r           # Retomar el último chat (también --resume)
malaak --demo       # Probar sin red ni credenciales
malaak --version    # Ver la versión instalada
```

Prueba `malaak --demo`: pulsa `r` en **Diseño**, escribe una respuesta y pulsa `Enter`. El mensaje aparece en el historial de la demo y nadie lo recibe. Con `Ctrl+C` puedes salir desde cualquier vista.

`malaak -r` abre el último chat con el editor listo. Si aún no has abierto ninguno o el chat ya no está disponible, verás **Todos los chats**. `malaak login` sirve para vincular Telegram o abrir la sesión actual.

## Cómo funciona

La misma interfaz puede conectarse a Telegram o funcionar sin red. Con una cuenta real, TDLib se comunica directamente con Telegram. En la demo, un simulador local responde a las mismas acciones con conversaciones ficticias.

```mermaid
flowchart TB
    UI["Terminal · OpenTUI<br/>Bandeja, historial y editor"]
    Core["Malaak · Rust<br/>Chats, respuestas y borradores"]
    Client["TDLib"]
    Demo["Simulador local<br/>Conversaciones en memoria"]
    Server["Telegram"]
    Disk[("Datos locales<br/>Sesión, caché y último chat")]

    UI <-->|Teclado y pantalla| Core
    Core <-->|malaak o malaak -r| Client
    Core <-->|malaak --demo| Demo
    Client <-->|MTProto| Server
    Client <--> Disk
```

Para seguir el recorrido en el código: [interfaz](src/ui/mod.rs) → [estado de los chats](src/inbox.rs) → [TDLib](src/telegram.rs) o [demo](src/demo.rs).

### Sesión y datos locales

TDLib guarda la sesión y la caché en `~/Library/Application Support/Malaak` en macOS. Puedes elegir otro directorio privado con `MALAAK_DATA_DIR`. Solo una instancia puede usar cada directorio. Para reanudar, Malaak guarda el identificador del último chat. Los borradores y sus adjuntos se conservan mientras la aplicación está abierta.

Salir de la terminal mantiene tu sesión. Para revocar el acceso, abre **Dispositivos** en Telegram y cierra la sesión de Malaak.

## Teclado

Abre un chat con `Enter` y escribe directamente. El editor se queda abajo y sigue listo para el siguiente mensaje después de enviar. Cada chat conserva su borrador, incluida la foto adjunta, mientras Malaak está abierto. Puedes recorrer la bandeja sin cambiar de conversación hasta que abras otra.

| Dónde | Tecla | Acción |
| --- | --- | --- |
| Bandeja | `↑` / `↓` o `j` / `k`, `Enter` | Elegir un chat, abrirlo y empezar a escribir |
| Bandeja | `Esc` | Retomar el chat abierto |
| Bandeja, historial o editor | `Tab` | Alternar entre **Todos los chats** y **Pendientes** |
| Bandeja, historial o editor | `Ctrl+K` | Buscar por nombre o último mensaje entre los chats cargados |
| Bandeja | `l` | Cargar más chats de la lista principal |
| Bandeja o historial | `/` / `r` / `n` | Buscar / responder a la mención o al último mensaje recibido / siguiente pendiente |
| Editor | `Enter` | Enviar y seguir escribiendo |
| Editor | `Shift+Enter` o `Ctrl+J` | Insertar una línea nueva |
| Editor | `Ctrl+R` | Activar o cancelar la respuesta a un mensaje sin borrar el texto |
| Editor | `Ctrl+V` | Pegar una captura, una imagen o texto desde el portapapeles local |
| Editor | `Ctrl+O` | Escribir o pegar la ruta de una foto; `Enter` la adjunta y `Esc` cancela |
| Editor | `Ctrl+X` | Quitar la foto o cancelar su preparación sin borrar el texto |
| Editor | `PgUp` / `PgDn` | Desplazar el historial sin salir del editor |
| Editor | `Esc` | Pasar al historial |
| Historial | `↑` / `↓`, `PgUp` / `PgDn` | Recorrer mensajes y cargar anteriores al subir |
| Historial | `u` / `End` | Pedir otra tanda de mensajes anteriores / ir al final del historial cargado |
| Historial | `Enter` / `Esc` | Volver a escribir / ir a la bandeja |
| Bandeja o historial | `q` | Salir (`Ctrl+C` también funciona en el editor) |

En una terminal de 80 columnas se muestra una vista a la vez; desde 96 columnas, la lista y el chat comparten pantalla. Antes de abrir un chat se ve una vista previa del último mensaje.

### Historial

Al abrir una conversación desde **Todos los chats**, Malaak busca los 40 mensajes más recientes, aunque Telegram entregue primero solo uno. En **Pendientes** puede abrir el contexto de una mención. Para leer mensajes anteriores, sube con `PgUp` (`Fn+↑` en Mac), con la rueda o con `Esc` y `↑`. Al acercarte al principio se carga la siguiente tanda. `Enter` desde el historial devuelve el foco al editor.

### Fotos

Usa `Ctrl+V` para pegar una captura o `Ctrl+O` para adjuntar un archivo JPEG, PNG o WebP. También puedes arrastrar una foto al editor si la terminal pega su ruta. Si la ruta aparece como texto, pulsa `Enter` para preparar la vista previa. Cuando veas la miniatura, añade un comentario opcional y pulsa `Enter` para enviar. Se admite una foto por mensaje.

Malaak prepara una copia JPEG temporal de hasta 2560 píxeles por lado para Telegram. En el historial, OpenTUI muestra las miniaturas disponibles mediante Kitty, Sixel o bloques de color según la terminal. Los mensajes con fotos secretas o marcadas como spoiler conservan la etiqueta de texto.

## Compilar desde el código fuente

Necesitas Rust 1.89 o posterior, `curl`, `unzip`, Python 3 y OpenSSL 3 (`brew install openssl@3` en macOS). El instalador de bibliotecas contempla macOS y Linux con glibc, en arm64 y x86_64.

```sh
git clone https://github.com/jeftezmont/Malaak.git
cd Malaak
sh scripts/setup-native.sh
cargo run --locked -- --demo
```

El script verifica los SHA-256 de OpenTUI 0.9.17 y TDLib 1.8.61. Para probar con tu cuenta, obtén un par de aplicación en [my.telegram.org/apps](https://my.telegram.org/apps), define `TELEGRAM_API_ID` y `TELEGRAM_API_HASH` en tu terminal y ejecuta `cargo run --locked`. Estas variables de desarrollo no se incorporan al binario.

Consulta [Distribución](docs/distribucion.md) para preparar un ejecutable con las credenciales de tu propia aplicación, firmarlo y generar el cask.

### Pruebas

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Las pruebas usan una cuenta ficticia en memoria. Un decodificador independiente lee el QR de las celdas que dibuja OpenTUI y comprueba su sustitución al rotar el token. La confirmación final de una cuenta real se hace desde el móvil.
