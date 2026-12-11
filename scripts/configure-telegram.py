"""Set up the builder's Telegram application, never an end user's session."""
from getpass import getpass
import os
from pathlib import Path
import re
import sys

path = Path.home() / ".config/malaak/telegram-app"
if path.exists():
    sys.exit(f"Ya existe {path}. Muévelo antes de configurar otra aplicación.")
if not sys.stdin.isatty():
    sys.exit("Ejecuta este comando en una terminal interactiva.")

print("Usa la aplicación Malaak de https://my.telegram.org/apps.")
print("El par de la aplicación podrá extraerse del binario público.")
api_id = getpass("api_id: ").strip()
api_hash = getpass("api_hash: ").strip()
if not re.fullmatch(r"[0-9]{1,10}", api_id) or not 0 < int(api_id) < 2**31:
    sys.exit("El api_id debe ser un número positivo de 32 bits.")
if not re.fullmatch(r"[0-9a-fA-F]{32}", api_hash):
    sys.exit("El api_hash debe tener 32 caracteres hexadecimales.")

os.umask(0o077)
path.parent.mkdir(parents=True, exist_ok=True)
with path.open("x", encoding="ascii") as app:
    app.write(f"{int(api_id)}:{api_hash}\n")
print("Aplicación configurada. Ejecuta sh scripts/install.sh para actualizar Malaak.")
