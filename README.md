<div align="center">

<img src="docs/img/hero.svg" alt="PresenceForge: tu Discord Rich Presence, a tu manera" width="100%">

<br>

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=for-the-badge&logo=windows11&logoColor=white)
![Portable](https://img.shields.io/badge/portable-3%2C7%20MB-8E81FF?style=for-the-badge)
![Sin telemetría](https://img.shields.io/badge/telemetr%C3%ADa-ninguna-23A55A?style=for-the-badge)
![Licencia MIT](https://img.shields.io/badge/licencia-MIT-F2F3F5?style=for-the-badge)

**[⬇️ Descargar](../../releases/latest)** · [Guía de instalación](#-guía-de-instalación) · [Guía de uso](#-guía-de-uso) · [Seguridad](#-seguridad) · [Preguntas frecuentes](#-preguntas-frecuentes)

</div>

<br>

<p align="center">
  <img src="docs/img/demo.gif" alt="Demostración: editar un preset con barra de progreso, activarlo y cambiar a otro con la paleta de comandos" width="860">
</p>

## ✨ Qué es

**PresenceForge** es un gestor de **Discord Rich Presence** para Windows. Diseña lo que aparece en tu perfil («Jugando a…», «Escuchando…», «Viendo…») con textos, imágenes, botones y tiempo, guárdalo en una biblioteca y cámbialo con un clic, con un atajo o de forma automática.

Es un único `.exe` portable, sin instalador, que habla con Discord **solo por el canal local oficial**, como cualquier juego. Nunca te pide el token ni toca tu cuenta.

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>🎨 Editor en vivo</h3>
      Tipo de actividad, nombre, dos líneas con enlace, imagen grande y pequeña, grupo («2 de 4»), hasta 2 botones y vista previa idéntica a la de Discord, con el JSON exacto que se enviará.
    </td>
    <td width="33%" valign="top">
      <h3>⏯️ Barra de progreso</h3>
      El modo <b>Reproduciendo</b> muestra una barra como la de Spotify o YouTube: elige la duración, en qué punto empieza y si se repite al terminar.
    </td>
    <td width="33%" valign="top">
      <h3>🤖 Automatización</h3>
      Rotación entre presets, horarios por día y hora, y reglas por programa: «si está abierto <code>code.exe</code>, muestra <i>Programando</i>».
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>📚 Biblioteca</h3>
      Favoritos, etiquetas, búsqueda, reordenar, duplicar, importar y exportar <code>.pfpreset</code>, y deshacer/rehacer. Trae 10 presets listos, con sus propias imágenes.
    </td>
    <td valign="top">
      <h3>⚡ Siempre a mano</h3>
      Bandeja del sistema, atajos globales, paleta de comandos (<code>Ctrl+K</code>) e inicio con Windows. En la bandeja usa unos 4 MB de RAM y 0 % de CPU.
    </td>
    <td valign="top">
      <h3>🛡️ Segura por diseño</h3>
      Solo envía <code>SET_ACTIVITY</code>, valida cada campo y respeta un límite de envíos más estricto que el de Discord. Sin telemetría ni conexiones propias.
    </td>
  </tr>
</table>

## 🖼️ Capturas

| Biblioteca | Editor con barra de progreso |
| :---: | :---: |
| ![Biblioteca de presets con iconos](docs/img/biblioteca.png) | ![Editor con vista previa y barra de progreso](docs/img/editor.png) |
| **Automatización** | **Tema claro** |
| ![Rotación, horarios y reglas por programa](docs/img/automatizacion.png) | ![Biblioteca en tema claro](docs/img/biblioteca-claro.png) |

<details>
<summary><b>Más capturas</b></summary>
<br>

| Primer arranque | Seguridad |
| :---: | :---: |
| ![Asistente del primer arranque](docs/img/onboarding.png) | ![Pantalla de seguridad](docs/img/seguridad.png) |

</details>

## 🚀 Guía de instalación

> **Necesitas:** Windows 10 u 11 y **Discord de escritorio** (Stable, PTB o Canary). Discord en el navegador no admite Rich Presence.

### 1. Descarga y abre

1. Descarga **`PresenceForge-x64.zip`** de la [última versión](../../releases/latest).
2. Descomprímelo donde quieras: escritorio, `Documentos` o un USB.
3. Abre **`PresenceForge.exe`**. No hay que instalar nada ni ser administrador.

> [!NOTE]
> Windows SmartScreen puede avisar de que el programa «no es común» porque el exe no está firmado. Pulsa **Más información → Ejecutar de todas formas**. Si prefieres comprobarlo antes, el `SHA256SUMS.txt` de cada versión trae la huella del ZIP, y puedes compilarlo tú desde el código ([Desarrollo](#️-desarrollo)).

La app necesita **WebView2**, que ya viene con Windows 11 y con Windows 10 actualizado. Si faltara, te lo dice y te lleva a la descarga oficial de Microsoft.

### 2. Crea tu Application ID (gratis, 1 minuto)

Discord muestra cada presencia a nombre de una «aplicación» del Developer Portal. El asistente del primer arranque te guía, pero estos son los pasos:

1. Entra en el **[Discord Developer Portal](https://discord.com/developers/applications)** con tu cuenta.
2. Pulsa **New Application**, ponle un nombre (por ejemplo «Mi estado») y créala.
3. En **General Information**, copia el **Application ID**, un número de 17 a 20 cifras.
4. Pégalo en PresenceForge, en el asistente o en **Ajustes → Application ID global**.

> [!TIP]
> Con un solo Application ID te bastan todos los presets, porque cada uno puede mostrar su propio nombre. Solo necesitas otro si quieres usar los *Art Assets* de otra aplicación.

### 3. Activa tu primera presencia

1. Comprueba que en Discord está activado **Ajustes → Privacidad de la actividad → Compartir tu actividad**.
2. En la **Biblioteca**, pulsa **Activar** en cualquier preset.
3. El indicador de abajo a la izquierda pasa a **Presencia activa** y tu perfil de Discord la muestra.

¡Listo! Si cierras la ventana, PresenceForge sigue en la bandeja con la presencia activa.

## 🎛️ Guía de uso

<details>
<summary><b>Crear y editar un preset</b></summary>
<br>

Pulsa **Nuevo preset** (`Ctrl+N`) o **Editar** en una tarjeta. El editor guarda solo mientras escribes, y `Ctrl+S` guarda al momento.

- **Tipo**: Jugando, Escuchando, Viendo o Compitiendo.
- **Nombre de la actividad**: lo que sale tras «Jugando a…». Si lo apagas, Discord usa el nombre de tu aplicación.
- **Primera y segunda línea**: textos libres, con enlace opcional.
- **En la lista de miembros mostrar**: el nombre, la primera línea o la segunda.
- Cada campo tiene un interruptor **Enviar este campo**, para apagarlo sin borrarlo.

La **vista previa** de la derecha se ve como en Discord (perfil o tarjeta, oscuro o claro) y te avisa de cualquier problema antes de enviarlo.

</details>

<details>
<summary><b>Tiempo y barra de progreso</b></summary>
<br>

En **Tiempo → Mostrar** eliges qué cuenta Discord:

| Modo | Qué se ve |
|---|---|
| Tiempo desde que se activa | «00:12 transcurrido» |
| Tiempo acumulado | Igual, pero sobrevive a reinicios de la app |
| Desde / hasta una fecha | Transcurrido desde una fecha o cuenta atrás hasta ella |
| Cuenta atrás de una duración | «quedan 59:48» |
| Hora local | La hora del día, desde medianoche |
| **Reproduciendo (barra de progreso)** | Una barra con el tiempo transcurrido y el total, como una canción o un vídeo |

En **Reproduciendo** pones la **duración total** (por ejemplo `3:30` o `1:02:00`), en qué punto **empieza** y si se **repite al terminar**. Discord solo dibuja la barra con **Escuchando** o **Viendo**; con otro tipo verás una cuenta atrás, y el editor te ofrece cambiarlo con un clic.

</details>

<details>
<summary><b>Imágenes</b></summary>
<br>

Cada preset tiene una **imagen grande** y una **pequeña**, con texto al pasar el ratón. Puedes usar:

- la **URL https** de cualquier imagen pública (PNG, JPEG, GIF o WebP animado; como mucho 256 caracteres), o
- la **clave** de una imagen subida a tu aplicación en **Developer Portal → Rich Presence → Art Assets**.

Los presets incluidos traen iconos propios del proyecto, sin logos de marcas. Puedes cambiarlos por los tuyos.

</details>

<details>
<summary><b>Botones y variables</b></summary>
<br>

- **Botones**: hasta 2, con texto y enlace. Ojo: Discord no te los enseña en tu propio perfil, solo a los demás.
- **Variables**: se sustituyen solas en cualquier texto.

| Variable | Se convierte en |
|---|---|
| `{time}` / `{date}` | Hora y fecha actuales |
| `{uptime}` | Tiempo desde que activaste el preset |
| `{counter}` | Veces que lo has activado |
| `{preset}` | Nombre del preset |
| `{random:a\|b\|c}` | Una opción al azar en cada activación |

</details>

<details>
<summary><b>Automatización</b></summary>
<br>

En **Automatización** cambia el modo a **Automático** y combina:

- **Rotación**: pasa por varios presets cada X minutos, en orden o al azar.
- **Horarios**: «de lunes a viernes, de 9:00 a 14:00, *Trabajando*».
- **Por programa**: «si está abierto `code.exe`, *Programando*».

Si coinciden varias, gana el programa, después el horario y por último la rotación. Los cambios automáticos van como mucho uno cada 15 s.

</details>

<details>
<summary><b>Bandeja, atajos y paleta de comandos</b></summary>
<br>

- Al cerrar la ventana, la app sigue en la **bandeja** con la presencia activa. Desde su menú puedes activar favoritos, pausar o **Salir**, que quita la presencia.
- **Atajos globales** (Ajustes): pausar/reanudar y pasar al siguiente preset desde cualquier programa.
- **Paleta de comandos** (`Ctrl+K`): busca y activa cualquier preset o acción sin usar el ratón.

| Atajo | Acción |
|---|---|
| `Ctrl+K` | Paleta de comandos |
| `Ctrl+N` | Nuevo preset |
| `Ctrl+S` | Guardar ya |
| `Ctrl+D` | Duplicar el preset seleccionado |
| `Ctrl+Z` / `Ctrl+Y` | Deshacer / rehacer |
| `Supr` | Eliminar la tarjeta enfocada (con «Deshacer») |
| `Alt+↑` / `Alt+↓` | Mover la tarjeta enfocada |

</details>

<details>
<summary><b>Tus datos, copias y desinstalación</b></summary>
<br>

- La carpeta **`data/`** junto al exe activa el **modo portable**: configuración, presets y registros se guardan ahí. Para llevarte la app, copia la carpeta entera.
- Sin `data/`, los datos van a `%APPDATA%\PresenceForge`.
- **Ajustes → Datos** abre la carpeta. `backups/` guarda copias automáticas, y puedes exportar presets a `.pfpreset`.
- **Desinstalar**: desactiva «Iniciar con Windows» si lo activaste, cierra la app (también desde la bandeja) y borra la carpeta. Sin modo portable, borra también `%APPDATA%\PresenceForge` y `%LOCALAPPDATA%\dev.presenceforge.desktop`.

</details>

## 🔒 Seguridad

PresenceForge usa **exclusivamente** el mecanismo que Discord diseñó para esto: el canal local (*named pipe*) del cliente de escritorio y el comando `SET_ACTIVITY`.

- ❌ No pide, lee ni guarda tu **token**, tu contraseña ni tu sesión, y no usa la API web de Discord.
- ❌ No modifica Discord, no lee sus archivos ni su memoria y no automatiza tu cuenta.
- ✅ Valida cada campo antes de enviarlo y limita los envíos: como mucho 3 cada 20 s y un cambio automático cada 15 s.
- ✅ No tiene telemetría ni conexiones propias. Las imágenes por URL las descarga Discord, no la app.
- ✅ Un test automático falla si en el código aparece cualquier cosa prohibida (tokens, Gateway, API REST, lectura de memoria…).

Detalle completo en [`docs/SECURITY.md`](docs/SECURITY.md) y en la pantalla **Seguridad** de la app.

## ❓ Preguntas frecuentes

<details>
<summary><b>¿Me pueden banear por usarla?</b></summary>
<br>

Rich Presence por el canal local es la vía oficial: la usan miles de juegos y aplicaciones. Discord sanciona automatizar cuentas de usuario (*self-bots* con tu token), y PresenceForge no lo hace. Ningún programa puede prometer «riesgo cero absoluto» frente a otra plataforma, pero esta app no toca ninguna de las vías por las que se banea.

</details>

<details>
<summary><b>No veo la presencia en mi perfil</b></summary>
<br>

Comprueba que Discord de escritorio está abierto, que **Compartir tu actividad** está activado y que el indicador de la app dice **Presencia activa**. Si dice «Discord no está abierto», PresenceForge reintenta sola en cuanto lo abras.

</details>

<details>
<summary><b>No aparece la barra de progreso</b></summary>
<br>

La barra solo existe con **Escuchando** o **Viendo**. Con Jugando o Compitiendo, Discord muestra una cuenta atrás.

</details>

<details>
<summary><b>Mi imagen no aparece</b></summary>
<br>

Con una clave de asset, comprueba que la imagen está subida a *la misma* aplicación que el Application ID del preset (Discord tarda unos minutos en procesar las nuevas). Con una URL, que empiece por `https://` y no pase de 256 caracteres.

</details>

<details>
<summary><b>¿Por qué tarda en cambiar al pasar de un preset a otro?</b></summary>
<br>

Por el límite propio de envíos, que protege tu cuenta. Si cambias varias veces seguidas, solo se envía el último estado, en cuanto hay hueco.

</details>

<details>
<summary><b>¿Se rompe si Discord se reinicia?</b></summary>
<br>

No. Se reconecta sola y vuelve a poner la presencia.

</details>

## 📊 Rendimiento

Medido con `tools/bench` sobre la release (detalle en [`docs/TESTING.md`](docs/TESTING.md)):

| Tamaño del exe | Arranque | RAM con ventana | RAM minimizada | RAM en bandeja | CPU en bandeja |
| :---: | :---: | :---: | :---: | :---: | :---: |
| 3,7 MB | ~0,45 s | ~70 MB | ~40 MB | ~3,5 MB | 0 % |

## 🛠️ Desarrollo

Rust ([Tauri 2](https://tauri.app)) en el núcleo y el shell, y [Svelte 5](https://svelte.dev) con TypeScript en la interfaz. La arquitectura está en [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), las decisiones en [`docs/DECISIONS.md`](docs/DECISIONS.md) y las pruebas en [`docs/TESTING.md`](docs/TESTING.md).

```powershell
npm ci
npm run tauri dev
```

```powershell
npm run verify
```

`verify` ejecuta lo mismo que la CI: formato, clippy, cargo-deny, cargo-audit, tests de Rust con cobertura, svelte-check, ESLint, Prettier y los tests de la interfaz en Edge. La E2E (`npm run e2e`) y el benchmark (`npm run bench`) usan siempre un Discord simulado, nunca el real.

```powershell
npm run tauri build -- --no-bundle
```

```powershell
powershell -ExecutionPolicy Bypass -File tools\package.ps1
```

La primera orden compila el exe y la segunda crea `target/PresenceForge-x64.zip`. Las imágenes del README se regeneran con `node tools/e2e/screenshots.mjs`, `node tools/e2e/demo.mjs` (necesita `ffmpeg`) y `node tools/assets/readme-art.mjs`.

## 📄 Licencia

[MIT](LICENSE). Los iconos usan glifos de [Lucide](https://lucide.dev) (ISC). Los nombres de juegos y servicios de los presets de ejemplo pertenecen a sus dueños; PresenceForge no está afiliado a Discord.
