## 📦 Descarga

1. Descarga **`PresenceForge-x64.zip`** (abajo, en *Assets*).
2. Descomprímelo donde quieras y abre `PresenceForge.exe`. Es portable: no se instala y guarda todo en la carpeta `data/` de al lado.

Requisitos: Windows 10 u 11 de 64 bits y WebView2 (viene con Windows 11 y con Edge; si falta, la app te lleva a la descarga oficial de Microsoft). La guía completa está en el [README](https://github.com/alexdevsys/Discord_Presence#readme).

> Windows SmartScreen puede avisar de que el programa «no es común» porque el exe no está firmado: **Más información → Ejecutar de todas formas**. Antes puedes comprobar que es el original 👇

## 🔐 Comprobar que es el original

Compilado por GitHub Actions desde la etiqueta `{{TAG}}` (commit `{{COMMIT}}`), sin tocar ningún equipo personal.

**1. Huella SHA-256.** En PowerShell, en la carpeta de la descarga:

```powershell
Get-FileHash .\PresenceForge-x64.zip -Algorithm SHA256
```

| Archivo | SHA-256 |
|---|---|
| `PresenceForge-x64.zip` | `{{ZIP_SHA256}}` |
| `PresenceForge/PresenceForge.exe` (dentro del ZIP) | `{{EXE_SHA256}}` |

Las mismas huellas están en `SHA256SUMS.txt`. Si no coinciden, no lo abras.

**2. Procedencia firmada (opcional).** Con la [CLI de GitHub](https://cli.github.com):

```powershell
gh attestation verify .\PresenceForge-x64.zip --repo alexdevsys/Discord_Presence
```

Confirma que el ZIP salió del workflow de este repositorio y no se modificó después.
