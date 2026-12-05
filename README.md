# PresenceForge

Gestor de **Discord Rich Presence** para Windows: diseña tus propias presencias («Jugando a…», «Viendo…») con textos, imágenes, botones y tiempo, guárdalas en una biblioteca y cámbialas a mano o solas, según el horario o el programa que tengas abierto.

Es un único `.exe` portable de 3,5 MB. Habla con Discord **solo por el canal local oficial** y nunca usa tu token ni tu cuenta ([Seguridad](#seguridad)).

![Biblioteca de presets](docs/img/biblioteca.png)

## Qué puedes hacer

- **Editor completo**: tipo de actividad, nombre, dos líneas de texto con enlaces, imagen grande y pequeña (clave de asset o URL) con su texto, grupo («2 de 4»), tiempo (desde que la activas, persistente, desde/hasta una fecha, duración fija u hora local) y hasta 2 botones. Cada campo se puede apagar sin borrarlo.
- **Vista previa en vivo** como la verás en Discord (perfil o tarjeta, tema oscuro o claro), con la validación de cada campo y el JSON exacto que se enviará.
- **Variables**: `{time}`, `{date}`, `{uptime}`, `{counter}`, `{preset}` y `{random:a|b}`.
- **Biblioteca**: búsqueda sin tildes, favoritos, etiquetas, duplicar, reordenar, importar y exportar `.pfpreset`, deshacer y rehacer (50 pasos). Trae 10 presets de ejemplo que puedes editar y restablecer.
- **Automatización**: rotación entre presets, horarios por día y hora, y reglas por proceso («si está abierto `code.exe`, muestra *Programando*»).
- **Siempre a mano**: bandeja del sistema con menú, atajos globales configurables, paleta de comandos (`Ctrl+K`) e inicio con Windows.
- **Bilingüe** (español e inglés), tema oscuro, claro o del sistema, color de acento, Mica en Windows 11 y navegación completa con teclado.

| Editor con vista previa | Automatización |
|---|---|
| ![Editor](docs/img/editor.png) | ![Automatización](docs/img/automatizacion.png) |

| Primer arranque | Tema claro |
|---|---|
| ![Onboarding](docs/img/onboarding.png) | ![Biblioteca en tema claro](docs/img/biblioteca-claro.png) |

## Requisitos

- Windows 10 u 11 (x64; hay build ARM64 experimental en la CI).
- **Discord de escritorio** abierto, con *Ajustes → Privacidad de la actividad → Compartir tu actividad* activado. Funciona con Stable, PTB y Canary. Discord en el navegador no ofrece Rich Presence.
- **WebView2**: viene con Windows 11 y con Windows 10 actualizado. Si faltara, la app te lo dice y te lleva a la descarga oficial de Microsoft.

## Instalación

1. Descarga `PresenceForge-x64.zip` y descomprímelo donde quieras (escritorio, `Documentos`, un USB…).
2. Abre `PresenceForge.exe`. No hace falta instalar nada ni ser administrador.

La carpeta `data/` que va junto al exe activa el **modo portable**: configuración, presets y registros se guardan ahí. Para llevarte la app, copia la carpeta entera. Para **desinstalarla**, ciérrala (también desde la bandeja) y borra la carpeta. Si activaste «Iniciar con Windows», desactívalo antes. Sin `data/`, los datos van a `%APPDATA%\PresenceForge`; en ese caso borra también esa carpeta y `%LOCALAPPDATA%\dev.presenceforge.desktop` (la caché de WebView2).

## Primeros pasos: tu Application ID

Discord muestra cada presencia a nombre de una «aplicación» del Developer Portal. Crear una es gratis y lleva un minuto. La app incluye un asistente (*Ajustes → Ayúdame a conseguirlo*) con estos pasos:

1. Entra en el [Discord Developer Portal](https://discord.com/developers/applications) con tu cuenta.
2. Pulsa **New Application**, ponle un nombre y créala. Ese nombre sale en «Jugando a *…*» si el preset no define el suyo.
3. En **General Information**, copia el **Application ID** (un número de 17 a 20 cifras) y pégalo en PresenceForge.
4. Opcional: en **Rich Presence → Art Assets**, sube imágenes y usa su clave en el campo «Imagen» de un preset. También puedes pegar la URL de una imagen.

Con un solo Application ID puedes tener todos los presets, porque cada uno puede cambiar el nombre que se muestra. Si quieres que uno salga con otra aplicación (por ejemplo, para usar sus propios assets), ponle su **Application ID propio** en el editor.

## Atajos

| Atajo | Acción |
|---|---|
| `Ctrl+K` | Paleta de comandos: buscar, activar o editar cualquier preset |
| `Ctrl+N` | Nuevo preset |
| `Ctrl+S` | Guardar ya (el editor guarda solo al dejar de escribir) |
| `Ctrl+D` | Duplicar el preset seleccionado |
| `Ctrl+Z` / `Ctrl+Y` | Deshacer / rehacer en la biblioteca |
| `Supr` | Eliminar la tarjeta enfocada (con «Deshacer») |
| `Alt+↑` / `Alt+↓` | Mover la tarjeta enfocada |
| Globales (Ajustes) | Pausar o reanudar y pasar al siguiente preset, desde cualquier programa |

## Seguridad

PresenceForge usa **exclusivamente** el mecanismo que Discord diseñó para esto: el canal local (named pipe) del cliente de escritorio y el comando `SET_ACTIVITY`, como cualquier juego.

- No pide, lee ni guarda tu token, tu contraseña ni tu sesión. No usa la API web de Discord.
- No modifica Discord ni lee sus archivos o su memoria. No automatiza mensajes ni ninguna otra acción de tu cuenta.
- Valida cada campo antes de enviarlo y respeta un límite propio más estricto que el de Discord: como mucho 3 envíos cada 20 s y un cambio automático cada 15 s.
- Sin telemetría ni conexiones de red. La única excepción es el avatar opcional, que se descarga del CDN de Discord si lo activas.
- Un test automático falla si en el código aparece cualquier cosa prohibida (tokens, Gateway, API REST, lectura de memoria…).

Detalle completo en [`docs/SECURITY.md`](docs/SECURITY.md) y en la pantalla *Seguridad* de la app.

**Marcas.** Los presets de ejemplo solo traen textos: el exe no contiene logos de terceros. Para las imágenes, sube tus propios assets o usa URLs. Es una herramienta de uso personal y los nombres de juegos y servicios pertenecen a sus dueños.

## Preguntas frecuentes

**¿Me pueden banear por usarla?**
Rich Presence por el canal local es la vía oficial: la usan miles de juegos y apps. Lo que Discord sanciona es automatizar cuentas de usuario (self-bots con tu token), y PresenceForge no lo hace. Ningún programa puede prometer «riesgo cero absoluto» frente a otra plataforma, pero esta app no toca ninguna de las vías por las que se banea.

**No veo la presencia en mi perfil.**
Comprueba que Discord de escritorio está abierto, que «Compartir tu actividad» está activado y que el indicador de abajo a la izquierda dice «Presencia activa». Si dice «Discord no está abierto», PresenceForge reintenta solo en cuanto lo abras. Ojo: los **botones** no los ves en tu propio perfil, solo los demás.

**El nombre que sale no es el que he puesto.**
Si el campo «Nombre de la actividad» está apagado o vacío, Discord usa el nombre de la aplicación del Developer Portal. En el editor, «En la lista de miembros mostrar» decide si en la lista de miembros sale el nombre, la primera línea o la segunda.

**Mi imagen no aparece.**
Con una clave de asset, comprueba que está subida a *la misma* aplicación que el Application ID del preset y que la clave coincide (Discord tarda unos minutos en procesar los assets nuevos). Con una URL, que empiece por `https://` y no pase de 256 caracteres. La vista previa no descarga imágenes: solo muestra la clave o el dominio.

**¿Por qué tarda en cambiar al pasar de un preset a otro?**
Por el límite propio de envíos, que protege tu cuenta. Si cambias varias veces seguidas, se envía solo el último estado en cuanto hay hueco.

**¿Qué pasa al cerrar la ventana?**
Por defecto sigue en la bandeja, con la presencia activa y unos 7 MB de memoria. «Salir» en el menú de la bandeja quita la presencia y cierra la app. Puedes cambiarlo en Ajustes.

**¿Se rompe si Discord se reinicia?**
No. Se reconecta sola y vuelve a poner la presencia.

**¿Dónde están mis datos? ¿Cómo hago copia?**
En *Ajustes → Datos* verás la carpeta y un botón para abrirla. `presets.json` y `config.json` son tus datos, y `backups/` guarda copias automáticas. También puedes exportar presets a `.pfpreset`.

## Rendimiento

Medido con `tools/bench` en un Ryzen 5 3600 con Windows 10 (detalle en [`docs/TESTING.md`](docs/TESTING.md)):

| .exe | Arranque | RAM con ventana | RAM en bandeja | CPU en bandeja |
|---|---|---|---|---|
| 3,5 MB | ~0,5 s | ~95 MB | ~7 MB | 0 % |

## Desarrollo

Rust (Tauri 2) en el núcleo y el shell, y Svelte 5 + TypeScript en la UI. La arquitectura está en [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), las decisiones en [`docs/DECISIONS.md`](docs/DECISIONS.md) y las pruebas en [`docs/TESTING.md`](docs/TESTING.md).

```powershell
npm ci
npm run tauri dev
```

```powershell
npm run verify
```

`verify` ejecuta lo mismo que la CI: formato, clippy, cargo-deny, cargo-audit, tests de Rust con cobertura, svelte-check, ESLint, Prettier y los tests de la UI en Edge. La E2E contra la release (`npm run e2e`) y el benchmark (`npm run bench`) usan siempre un Discord simulado.

```powershell
npm run tauri build -- --no-bundle
```

```powershell
powershell -ExecutionPolicy Bypass -File tools\package.ps1
```

La primera orden compila el exe y la segunda crea `target/PresenceForge-x64.zip`.

## Licencia

MIT.
