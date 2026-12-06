# ARCHITECTURE — PresenceForge

> Diseño técnico. Las cifras y hechos del protocolo (límites, códigos, unidades) están en [RESEARCH.md](RESEARCH.md); las decisiones y sus alternativas, en [DECISIONS.md](DECISIONS.md); las fases, en [PLAN.md](PLAN.md). Este documento describe **mecanismos** y se actualiza con lo que realmente se construya.

## 1. Principios

1. **El núcleo es la única fuente de verdad y funciona sin UI.** La ventana es una vista desechable: se destruye al cerrar a la bandeja y se recrea al abrir. La presencia, la rotación, los horarios y las reglas por proceso siguen funcionando sin ella.
2. **Seguridad de la cuenta por construcción.** Un único canal hacia Discord: el pipe IPC local con `SET_ACTIVITY`. No existe en el código ningún camino hacia tokens, Gateway, REST, archivos o procesos de Discord. Lo vigila un test que escanea el código (`no_forbidden_apis`).
3. **Reconciliación, no órdenes sueltas.** El motor declara la presencia *deseada*; el cliente de Discord la converge con lo enviado respetando conexión, limitador y errores. Así la reconexión, el *coalescing* y la reaplicación salen de un único mecanismo.
4. **Actores con un único dueño.** Cada recurso (pipe, estado de la app, disco) lo posee una sola tarea `tokio`; el resto se comunica por canales. Sin locks compartidos complejos.
5. **Todo lo dependiente del entorno es inyectable** (reloj, nombre del pipe, lista de procesos, carpeta de datos, RNG) para poder probarlo de forma determinista.
6. **Coste cero en reposo.** Nada de bucles de sondeo: temporizadores calculados al siguiente instante relevante y sondeos solo donde no hay eventos (procesos), con cadencia sensata y solo si hay reglas activas.

## 2. Vista general

```
┌──────────────────────────── presenceforge.exe (un proceso) ────────────────────────────┐
│                                                                                         │
│  src-tauri (shell)                         crates/presenceforge-core (sin Tauri)        │
│  ┌─────────────────────────┐    comandos   ┌──────────────────────────────────────────┐ │
│  │ commands.rs  events.rs  │──────────────▶│ engine (actor)                           │ │
│  │ window.rs (crear/destru)│◀──────────────│  · estado, modos, precedencias           │ │
│  │ tray.rs  shortcuts.rs   │   snapshots   │  · rotación · horarios · procesos        │ │
│  │ single-instance, boot   │   y estado    │  · plantillas · deshacer                 │ │
│  └───────────▲─────────────┘               └───────┬───────────────────────┬──────────┘ │
│              │ IPC Tauri (invoke/eventos)          │ presencia deseada     │ documentos │
│  ┌───────────┴─────────────┐               ┌───────▼──────────┐   ┌────────▼─────────┐ │
│  │ WebView2 + Svelte 5     │               │ discord::client   │   │ store (actor)    │ │
│  │ (se destruye en bandeja)│               │ (actor, dueño del │   │ JSON versionado, │ │
│  └─────────────────────────┘               │  pipe) + limitador│   │ escritura atómica│ │
│                                            └───────┬──────────┘   └────────┬─────────┘ │
└────────────────────────────────────────────────────┼───────────────────────┼───────────┘
                                                     │ \\?\pipe\discord-ipc-N │ data/ o %APPDATA%\PresenceForge
                                              Cliente de Discord              Disco
```

## 3. Estructura del repositorio

```
Discord_Presence/                      raíz del repo (producto: PresenceForge)
├─ Cargo.toml                          workspace (edición 2024, resolver 3, [workspace.lints])
├─ crates/presenceforge-core/
│  ├─ src/
│  │  ├─ lib.rs
│  │  ├─ model/          preset.rs, template.rs (ActivityTemplate, Field<T>, TimeMode), config.rs, ids.rs
│  │  ├─ discord/        frame.rs, protocol.rs, transport.rs, client.rs (actor), activity.rs,
│  │  │                  validate.rs, limiter.rs, backoff.rs, error.rs
│  │  ├─ engine/         mod.rs (actor), resolve.rs (precedencias), rotation.rs, schedule.rs,
│  │  │                  process_rules.rs, timers.rs
│  │  ├─ templating/     parser.rs, render.rs
│  │  ├─ store/          paths.rs, atomic.rs, schema.rs, migrations/, defaults.rs (+ defaults/*.json),
│  │  │                  import_export.rs, history.rs
│  │  └─ platform/       clock.rs, processes.rs, autostart.rs, os.rs (traits + impl. Windows)
│  ├─ tests/             ipc_integration.rs, store_integration.rs, engine_integration.rs,
│  │                     no_forbidden_apis.rs, support/mock_discord.rs
│  └─ examples/          live_check.rs (verificación contra Discord real con NUESTRO cliente)
├─ src-tauri/
│  ├─ src/               main.rs, app.rs (arranque y ciclo de vida), window.rs, tray.rs,
│  │                     shortcuts.rs, commands.rs, events.rs, webview2.rs
│  ├─ capabilities/main.json, tauri.conf.json, build.rs, icons/
├─ src/                  frontend (ver §9)
├─ e2e/                  WebdriverIO + tauri-driver
├─ tools/                discord-probe/ (investigación), bench/ (presupuestos de rendimiento)
├─ docs/                 RESEARCH, ARCHITECTURE, PLAN, DECISIONS, SECURITY, TESTING
└─ .github/workflows/ci.yml
```

La separación `core` (sin dependencia de Tauri) / `src-tauri` (shell) es una desviación consciente del árbol orientativo de la especificación: hace **demostrable** que el núcleo funciona sin UI, acelera los tests (no compilan Tauri) y permite medir la cobertura del núcleo de forma aislada (ver DECISIONS).

## 4. Núcleo Discord

### 4.1 Transporte y framing

- Candidatos `\\?\pipe\discord-ipc-0` … `9` en orden. El cliente es genérico sobre el trait `Connector` (`discord::transport`): en producción `NamedPipeConnector::discord()`; en pruebas, pipes con un prefijo privado o flujos en memoria, de modo que nunca se toca el Discord real del equipo de desarrollo (D-034).
- Apertura directa con `tokio::net::windows::named_pipe::ClientOptions` (sin comprobar antes la existencia de la ruta, porque consultar metadatos de un pipe puede consumir una instancia). `ERROR_FILE_NOT_FOUND` → siguiente índice; `ERROR_PIPE_BUSY` → hasta 3 reintentos cortos sobre el mismo índice antes de pasar al siguiente.
- Frame: cabecera `opcode: u32 LE` + `len: u32 LE` + JSON UTF-8. **Cada frame se serializa en un único buffer** y se escribe completo. Los opcodes (0 HANDSHAKE, 1 FRAME, 2 CLOSE, 3 PING, 4 PONG) se decodifican a un `enum` con un `TryFrom<u32>` que rechaza valores desconocidos (nunca transmutaciones).
- Lectura **cancel-safe**: la tarea dueña del pipe lee con `AsyncReadExt::read` (cancelable sin perder datos) en un búfer de 4 KiB dentro de `select!`, y el estado parcial vive en `FrameDecoder` (`discord::frame`), que extrae frames completos (soporta frames partidos y varios pegados). La cabecera se comprueba antes de esperar el cuerpo: opcode desconocido o frame > 64 KiB → error tipado y reconexión (nunca reservas de memoria guiadas por una cabecera corrupta). Un EOF a mitad de frame es `Truncated`.
- `nonce` por petición: `pf-<sesión>-<secuencia>` (único por conexión, sin dependencias). Respuestas emparejadas **por nonce**, no por orden.

### 4.2 Cliente (actor) y máquina de estados

```
                 desired.client_id = None
   ┌──────────┐ ─────────────────────────▶ ┌──────────┐
   │   Idle   │ ◀───────────────────────── │  (any)   │
   └────┬─────┘   client_id disponible     └──────────┘
        ▼
 ┌──────────────┐  ningún pipe   ┌────────────────────────────┐
 │  Connecting  │──────────────▶ │ DiscordNotFound{retry_at}  │──(backoff 1 s→30 s + jitter)──┐
 └──────┬───────┘                └────────────────────────────┘                               │
        │ HANDSHAKE → READY (timeout 5 s)                    ◀───────────────────────────────┘
        ▼                                     CLOSE 4000 (client_id inválido)
 ┌──────────────┐ ──────────────────────────────────────────▶ ┌──────────────────────────────┐
 │  Connected   │                                              │ Error{InvalidClientId}       │
 │ (pipe N,     │◀─────── reconexión tras EOF / CLOSE ──────── │ (sin reintentos hasta que    │
 │  usuario)    │                                              │  cambie el client_id)        │
 └──────┬───────┘                                              └──────────────────────────────┘
        │ SET_ACTIVITY aceptado
        ▼
 ┌──────────────┐   error/close de rate limit   ┌───────────────────────┐
 │PresenceActive│ ────────────────────────────▶ │ RateLimited{until}    │── al vencer: reintenta lo deseado
 └──────────────┘                               └───────────────────────┘
```

**API del actor (handle clonable):**

- `DiscordClient::spawn(connector, ClientConfig)` arranca el actor; `handle()` da un `ClientHandle` clonable.
- `set_desired(Desired { client_id: Option<ApplicationId>, activity: Option<ValidatedActivity>, priority: Interactive | Background })` — no bloquea; sustituye lo deseado (*latest wins*). Si alguna petición pendiente fue interactiva, el envío se trata como interactivo.
- `status() -> watch::Receiver<ClientStatus>` con `state` (`Idle`, `Connecting{retry_in}`, `DiscordNotFound{retry_in}`, `Connected{pipe}`, `PresenceActive{pipe}`, `RateLimited{retry_in}`, `Error(FatalError)`), `user` (solo en memoria, `Debug` redactado), `rejection` (último `ERROR` de Discord, tal cual) y `confirmed` (actividad acusada en la conexión actual).
- `DiscordClient::shutdown(límite)` — envía `SET_ACTIVITY` con `activity: null` **respetando el limitador**, **espera el acuse** (cerrar el pipe justo después de limpiar puede hacer que la limpieza no se aplique) y cierra; si no da tiempo, solo cierra (D-035). Soltar el `DiscordClient` aborta el actor y cierra el pipe.

**Bucle de reconciliación.** En cada iteración el actor compara `desired` con `sent`:

1. `desired.client_id` ≠ `client_id` de la conexión → si había presencia, la limpia (con acuse); cierra y reconecta con el nuevo ID (cada preset puede tener su propio Application ID).
2. Conectado y `desired.activity` ≠ `sent` → pide turno al limitador; si no hay turno, programa un temporizador para `next_allowed()` y, al vencer, envía **lo deseado en ese momento** (*coalescing*). Si lo deseado vuelve a igualar lo enviado, no se envía nada (deduplicación).
3. Respuesta `evt: "ERROR"` a nuestro nonce: si es de validación, se publica `rejection {code, message}` y no se reintenta esa actividad (si lo rechazado era la limpieza, se cierra la conexión); si es de rate limit, `RateLimited` con backoff.
4. EOF, `CLOSE` genérico, frame inválido o sin respuesta en 10 s → reconexión con backoff exponencial y *jitter* (1 s → 30 s, `SplitMix64`); tras `READY`, se reaplica lo deseado respetando el limitador, que **no** se reinicia al reconectar.
5. Handshake: `READY` en 5 s (respondiendo a `PING` entre medias). `CLOSE 4000/4004` o `ERROR 4007` → `Error` fatal para ese Application ID; cualquier otro fallo → se prueba el siguiente pipe.

Toda la configuración (`ClientConfig`, `LimiterConfig`) solo puede **endurecer** los valores de producción (D-033).

`pid` = `std::process::id()`, de modo que Discord limpia la presencia si el proceso muere sin despedirse.

### 4.3 Limitador (en el núcleo)

Struct puro con reloj inyectado, dentro del actor:

- **Ventana deslizante**: como máximo **N envíos en cualquier ventana de W segundos** (por defecto 3 en 20 s, por debajo del límite documentado de 5/20 s) y un **espaciado mínimo** entre envíos (5 s). Garantiza el máximo en *cualquier* ventana, cosa que un token bucket con ráfaga no garantiza sin parámetros muy lentos.
- **Prioridad de fondo**: rotaciones, plantillas, horarios y reglas por proceso exigen además ≥ 15 s desde el último envío **de cualquier tipo** (la cadencia de la guía oficial heredada de `discord-rpc`; D-033 lo endurece respecto a D-008). La rotación nunca baja de 30 s.
- **Coalescing + deduplicación**: solo existe un estado deseado; nunca hay cola de actualizaciones intermedias.
- **Backoff ante rate limit** (CLOSE 4002, error 5011 o mensaje de límite): 60 s → 2 → 4 → 8 min (máx. 10 min); se reinicia tras un envío aceptado.
- **Handshakes**: como máximo 2 completados por minuto (una fuente no oficial afirma ese límite de conexiones).
- **Debounce de edición**: el motor agrupa las ediciones del preset activo (750 ms sin cambios) antes de declararlas deseadas, para no gastar turnos en palabras a medio escribir.

Los valores definitivos se fijan en `DECISIONS.md` a partir de `RESEARCH.md §Rate limit`.

### 4.4 Modelo de actividad, validación y serialización

```
ActivityTemplate (editable, con interruptores y variables)
   └─ render(ctx: hora, uptime, contador, rng) ─▶ RenderedActivity (texto final)
        └─ validate() ─▶ ValidatedActivity (newtype: solo construible validando)
             └─ protocol::set_activity_payload(pid, nonce, …) ─▶ SET_ACTIVITY (snapshots insta)
```

- Fase 3 (hecho): `Activity` es la actividad ya renderizada; su forma impide representar lo que no se ve (un `large_text` sin imagen, un `details_url` sin `details`) y solo admite los tipos 0/2/3/5. `ValidatedActivity` solo se construye con `Activity::validate()`, que normaliza (recorta, omite vacíos) y devuelve `Validation` con **todas** las incidencias.
- Fase 5: `ActivityTemplate` con `Field<T> { enabled, value }` (interruptor on/off sin perder el valor) y variables, que se renderiza a `Activity`.
- Cada incidencia lleva el campo con su nombre del protocolo (`buttons[0].label`…), una gravedad (error o aviso) y un código (`TooShort{min}`, `TooLong{max}`, `InvalidUrl`, `InsecureUrl`, `CredentialsInUrl`, `TooManyButtons{max}`, `EndNotAfterStart`, `TimestampOutOfRange`, `AssetKeyUppercase`…) con mensaje en español, que la UI traduce. Los límites son los verificados contra el cliente real (D-009): longitudes en unidades UTF-16 sobre el texto recortado; URL de imagen externa ≤ 256 aunque el esquema admita 300.
- Reglas de serialización: se omiten campos vacíos o desactivados (un array `buttons` vacío hace fallar la llamada); textos e imágenes sin su imagen no se envían; `type` solo 0/2/3/5; `timestamps` en milisegundos (D-010).
- La validación de Rust es la **autoridad**. La UI calcula contadores al instante con límites exportados desde Rust, y para la validación completa y la vista previa llama a `render_preview` (sin duplicar reglas en TypeScript).

## 5. Motor (engine)

Actor que posee el estado de la aplicación: configuración, biblioteca, estado de ejecución, automatización e historial de deshacer.

### 5.1 Modos y precedencia

- **Manual**: el usuario activó un preset; se queda hasta que lo desactive o vuelva a Automático.
- **Automático**: se resuelve por precedencia **proceso > horario > rotación**.
- **Pausa**: limpia la presencia sin olvidar qué estaba activo.

`resolve(mode, paused, manual, process_match, schedule_match, rotation_current) -> Option<(PresetId, Source)>` es una función pura (tests de tabla). El resultado se renderiza, se valida y se envía como deseado al cliente de Discord junto con su `client_id` (`preset.app_id` o el global).

### 5.2 Automatización

- **Rotación**: lista de presets, intervalo configurable (mínimo forzado acorde al limitador), secuencial o aleatoria (aleatoria sin repetir el anterior).
- **Horarios**: reglas `{preset, días, inicio, fin}` en hora local; si `fin < inicio`, cruza la medianoche; los solapes se resuelven por orden de la lista. El temporizador apunta a la siguiente frontera (y como máximo despierta cada 60 s para tolerar cambios de hora o reanudaciones).
- **Procesos**: si hay reglas activas, instantánea de procesos (Toolhelp32: solo nombres de ejecutable) cada 5 s, configurable. Para cambiar hace falta ver el proceso en 2 lecturas seguidas (o dejar de verlo en 2), para evitar parpadeos. Solo enumera nombres; nunca abre procesos ni lee su memoria.

### 5.3 Plantillas y tiempo

- Variables: `{time}`, `{date}`, `{uptime}`, `{random:a|b|c}`, `{counter}`, `{preset}`; `{{`/`}}` para llaves literales; variables desconocidas → aviso de validación.
- El renderizador devuelve también `refresh_at` (siguiente minuto para `{time}`, medianoche para `{date}`…). El refresco se envía con prioridad de fondo.
- `TimeMode`: ninguno · transcurrido desde la activación · desde fecha-hora · cuenta atrás hasta fecha-hora · duración fija · hora local (inicio = medianoche local, con reenvío a las 00:00) · transcurrido persistente (el inicio se guarda en `state.json` y sobrevive a reinicios).

### 5.4 Bucle del actor

`select!` sobre: canal de comandos · `sleep_until(próximo_despertar)` (mínimo entre rotación, frontera de horario, refresco de plantilla, sondeo de procesos y guardado pendiente) · cambios de estado del cliente de Discord. Cada cambio produce, si procede: nuevo deseado → cliente; documento modificado → store; snapshot/estado → UI (solo si hay ventana).

## 6. Store

- **Carpeta de datos** (D-026): modo portable si existe `data/` o `portable.flag` junto al exe (se usa `<exe>/data`); si no, `%APPDATA%\PresenceForge`. Dentro: `config.json`, `presets.json`, `state.json`, `backups/`, `logs/`. En modo portable se fija además `app.appDirectoriesOverride = Root(<exe>/data)` en tiempo de ejecución (Tauri ≥ 2.12), así que Tauri, el perfil de WebView2 y cualquier plugin escriben dentro de `data/` (cachés en `data/caches`, perfil en `data/EBWebView`): borrar la carpeta desinstala de verdad. Fuera del modo portable, el perfil de WebView2 queda en la ruta por defecto de Tauri (`%LOCALAPPDATA%\<identifier>\EBWebView`, carpeta local, no itinerante). Qué más escribe el sistema fuera de `data/` se comprueba con Process Monitor en la fase 8.
- **Esquema versionado**: cada archivo lleva `"schema": N`. Las migraciones v1→vN son funciones puras sobre `serde_json::Value` (no hace falta conservar structs antiguos), probadas con fixtures de cada versión.
- **Escritura atómica**: actor dedicado con debounce de 400 ms → escribe `*.tmp` en la misma carpeta → `sync_all` → copia el actual a `*.bak` → `rename` sobre el destino. Copias rotativas diarias en `backups/` (las 10 últimas).
- **Lectura tolerante**: si el JSON está corrupto o no migra → `.bak` → copia más reciente → valores por defecto; siempre con aviso visible y conservando el archivo dañado como `*.corrupt-<fecha>`.
- **Presets por defecto** embebidos en el binario con clave estable y revisión (`builtin_key`, `builtin_rev`). «Original/Modificado» se calcula comparando el contenido normalizado con el embebido. *Restablecer uno* reemplaza el contenido y conserva id, orden y favorito; *restablecer todos* recrea también los borrados y nunca toca los presets del usuario. Si una actualización trae una revisión nueva y el preset no estaba modificado, se actualiza solo; si estaba modificado, se avisa.
- **Importar/exportar `.pfpreset`**: JSON `{ format, schema, exported_at, presets[] }`, ≤ 1 MiB y ≤ 500 presets, validado campo a campo e importado con IDs nuevos. El Application ID se exporta (es público) salvo que el usuario lo excluya.
- **Deshacer/rehacer**: pila acotada (50) de instantáneas del documento de presets (pequeño, compartido con `Arc`); las ediciones del mismo campo en menos de 1 s se fusionan en un solo paso. `Ctrl+Z/Y` del editor y el «deshacer» de borrados o restablecimientos usan la misma pila.

## 7. Shell de escritorio (src-tauri)

### 7.1 Arranque

1. Argumentos (`--tray` al arrancar con Windows) → carpeta de datos → `tracing` a `data/logs` (rotación diaria, 7 archivos, sin datos personales).
2. Runtime `tokio` propio con pocos hilos (`tauri::async_runtime::set`, antes de construir la app).
3. Comprobación de WebView2 (`tauri::webview_version()`); si falta, diálogo nativo con enlace al Evergreen Bootstrapper oficial (nunca fallar en silencio).
4. Plugins: single-instance (siempre el primero; su callback nunca supone que la ventana existe: lanza `show_or_create`), global-shortcut; `setup`: arranca store → cliente Discord → motor, bandeja y atajos. La configuración de Tauri no declara ventanas (`"windows": []`): la ventana se crea desde Rust solo si no se arrancó con `--tray`.

### 7.2 Ventana desechable

- **Cerrar a la bandeja = destruir** (`destroy()`), no ocultar: ocultar no libera la memoria de WebView2. Se guarda la geometría en `state.json` antes de destruir.
- Mantener vivo el proceso: `RunEvent::ExitRequested { code: None }` (última ventana destruida) → `prevent_exit()`. `app.exit(0)` desde «Salir» llega con `code: Some(_)` y se deja pasar tras el apagado ordenado (limpiar presencia con acuse → vaciar el store).
- **Recrear**: `WebviewWindowBuilder` con la misma etiqueta, `data_directory = data/webview`, sin decoraciones, invisible hasta que la UI avise `ui_ready` (evita el destello blanco). Un único `show_or_create("main")`: si la ventana existe, se muestra y enfoca; si no, se construye desde `tauri::async_runtime::spawn` (la documentación avisa de que en Windows `build()` se bloquea dentro de comandos síncronos y manejadores de eventos) y, si la etiqueta aún no se ha liberado (`WindowLabelAlreadyExists`, porque `Destroyed` es asíncrono), se reintenta con un pequeño retardo.
- El botón «cerrar» llama a nuestro comando `window_close` (que hace `destroy()`), así la UI no necesita el permiso `allow-close`. `prevent_exit()` solo se aplica con `code: None`; un reinicio (`i32::MAX`) o `app.exit` pasan. Matices conocidos: impedir la salida también frena un `taskkill` sin `/F` (issue #13511).
- Antes de crear la ventana: `browser_accelerator_keys(false)` (desactiva F5, Ctrl+R, Ctrl+F, Ctrl+P; Tauri 2.13), sin devtools en release, menú contextual nativo anulado con `preventDefault` en `contextmenu` (Tauri no expone la opción). Los argumentos de WebView2 son propios (D-057) y repiten los que wry pone por defecto, porque los sustituyen.
- Tras destruir, se mide que los `msedgewebview2.exe` de nuestro perfil desaparecen y cuánta memoria queda (fase 5). Recortar el *working set* es solo un recurso cosmético: se documentará con sus dos métricas si llega a usarse.
- Apagado de Windows: puede terminar el proceso sin pasar por nuestro apagado; se hace limpieza *best effort* y, aun así, Discord retira la presencia al cerrarse el pipe o morir el `pid`.

### 7.3 Bandeja, atajos, instancia única, autoarranque

- **Bandeja**: menú con presets favoritos y recientes, pausar/reanudar, abrir, salir. Clic izquierdo abre la ventana (`show_menu_on_left_click(false)`); con `show_menu_on_right_click(false)` + `TrayIcon::show_menu()` (Tauri 2.13) el menú se reconstruye justo antes de mostrarse, sin reconstrucciones continuas. El manejador de menú se registra solo en el `TrayIconBuilder` (registrarlo también en el `Builder` lo ejecuta dos veces). Icono y *tooltip* reflejan el estado.
- **Atajos globales** configurables (activar/pausar, siguiente preset), registrados desde Rust (`RegisterHotKey` en una ventana oculta del plugin: funcionan sin ventana) y solo en estado `Pressed`; `AlreadyRegistered`/`FailedToRegister` se muestran en Ajustes. La UI no recibe permisos de `global-shortcut`.
- **Instancia única**: la segunda instancia avisa a la primera, que enfoca o recrea la ventana.
- **Inicio con Windows** (desactivado por defecto, D-023): valor en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` con la ruta actual del exe entre comillas y `--tray`; nunca HKLM. Se lee (sin modificarlo) `…\Explorer\StartupApproved\Run` para mostrar si el usuario lo desactivó desde el Administrador de tareas. En cada arranque se compara la ruta registrada con la actual y, si el exe se movió, se avisa y se ofrece actualizarla.

### 7.4 Apariencia nativa

- Barra de título propia (`decorations: false`, `data-tauri-drag-region` con doble clic para maximizar, `shadow: true` para el borde de 1 px y las esquinas redondeadas de Windows 11). Botones minimizar/maximizar con los permisos `allow-minimize`/`allow-toggle-maximize`; cerrar con nuestro comando.
- **Snap Layouts**: el menú flotante al pasar sobre «maximizar» **no es posible** en Tauri 2 (issue #4531, bloqueado por WebView2). Siguen funcionando Win+Z, Win+flechas y el ajuste al arrastrar al borde (D-024).
- **Efectos**: Tauri aplica solo el primer efecto de la lista y no informa si falla (en Windows 10, Mica no hace nada). Por eso se elige en Rust al construir la ventana: build ≥ 22000 → ventana transparente + Mica; Windows 10 → ventana opaca con el color de fondo del tema, sin Acrylic (rendimiento malo al mover/redimensionar e issue #12849). Mica no puede probarse en este equipo (Windows 10): se verifica en la VM/CI de la fase 5.

## 8. Superficie UI ↔ núcleo

Mínima, tipada y generada desde Rust (ver DECISIONS: generador de tipos).

| Comando | Propósito |
|---|---|
| `get_snapshot` | Estado completo inicial (config, presets, estado de ejecución, estado de Discord, límites de validación) |
| `preset_create` · `preset_update` · `preset_delete` · `preset_duplicate` · `preset_reorder` · `preset_set_favorite` | Biblioteca |
| `preset_reset` · `presets_reset_builtin` · `history_undo` · `history_redo` | Restablecer y deshacer |
| `presets_import` · `presets_export` | `.pfpreset` (diálogos nativos abiertos desde Rust) |
| `render_preview` | Plantilla → actividad renderizada + incidencias de validación |
| `activate` · `deactivate` · `pause` · `resume` · `next_preset` · `set_mode` | Activación y automatización |
| `config_update` · `shortcut_check` | Ajustes, rotación, horarios, reglas por proceso, atajos |
| `app_info` · `autostart_set` | Plataforma (Mica, idioma del sistema) e inicio con Windows |
| `open_external` · `open_data_dir` | Abre una URL `https` validada en el navegador del sistema / la carpeta de datos |
| `window_minimize` · `window_toggle_maximize` · `window_close` · `ui_ready` · `quit_app` | Ventana (cerrar = destruir o salir, según ajustes) y salir |

| Evento (núcleo → UI) | Contenido |
|---|---|
| `snapshot` | Documento cambiado (biblioteca/config) |
| `status` | Estado de Discord, preset efectivo y origen, rate limit con cuenta atrás |
| `toast` | Avisos humanos con acción sugerida |

Los eventos solo se emiten si existe la ventana. Al recrearla, la UI pide `get_snapshot`, así que nunca depende de eventos perdidos.

## 9. Frontend

```
src/
├─ main.ts · App.svelte (layout: barra de título, barra lateral, vista activa)
└─ lib/
   ├─ api/          invoke tipado + suscripción a eventos
   ├─ bindings/     tipos generados desde Rust (no se editan a mano)
   ├─ design/       tokens.css (colores, espaciado, radios, sombras, tipografía, movimiento), base.css
   ├─ i18n/         es.ts (referencia), en.ts; diccionario tipado: una clave que falte rompe la compilación
   ├─ stores/       app.svelte.ts (snapshot + estado), ui.svelte.ts, toasts.svelte.ts (runes)
   ├─ components/   TitleBar, Sidebar, StatusPill, PresetCard, FieldRow, ImageInput, TimeModePicker,
   │                ButtonsEditor, PartyEditor, VariableHelp, CommandPalette, Toasts, ConfirmDialog…
   ├─ preview/      tarjeta de actividad estilo Discord (perfil y popout, oscuro/claro) solo con CSS
   └─ views/        Library, Editor, Automation, Settings, Security, Onboarding, AppIdWizard
```

- Svelte 5 en modo *runes*, TypeScript estricto, sin SvelteKit (router de vistas interno).
- Nunca `{@html}` con contenido del usuario (regla de lint); Svelte escapa el texto por defecto.
- Accesibilidad: foco visible, roles ARIA, navegación completa con teclado, contraste AA, `prefers-reduced-motion`.

## 10. Seguridad

| Amenaza | Mitigación |
|---|---|
| Acción que ponga en riesgo la cuenta | Único canal IPC con `SET_ACTIVITY`; sin código de red; test `no_forbidden_apis`; revisión independiente en la fase 8 |
| XSS en la WebView (textos de presets) | Escapado de Svelte, prohibido `{@html}`, CSP estricta sin `unsafe-inline` en scripts |
| WebView comprometida | Capabilities mínimas: solo nuestros comandos listados en `build.rs` y eventos; sin fs, shell ni http; validación de argumentos en Rust |
| `.pfpreset` malicioso | Límite de tamaño y de cantidad, esquema estricto, URLs validadas, sin ejecución de nada |
| Apertura de URLs | Solo `https://` válidas, sin credenciales en la URL, abiertas desde Rust |
| Fugas de datos | Sin telemetría; logs sin datos personales (el usuario de `READY` solo vive en memoria para la vista previa); la UI no carga el avatar de Discord salvo que se active en Ajustes |
| Cadena de suministro | Dependencias mínimas justificadas, lockfiles, `cargo-deny` (licencias, avisos, orígenes), `cargo-audit`, `npm audit` |

**Permisos de la UI** (capability única para la ventana `main`): `core:event:allow-listen`, `core:event:allow-unlisten`, `core:window:allow-start-dragging`, `allow-minimize`, `allow-toggle-maximize`, `allow-internal-toggle-maximize`, `allow-is-maximized` y un `allow-<cmd>` por cada comando propio. Nada de `core:default`. `build.rs` declara los comandos con `AppManifest::commands(&[…])` (sin ese manifiesto Tauri no comprueba permisos de comandos propios) y `build.removeUnusedCommands: true`. El plugin `opener` no se concede a la UI: `open_external` valida en Rust y lo llama desde allí. `freezePrototype` se evalúa en la fase 4 (puede romper librerías).

CSP objetivo: `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: https://cdn.discordapp.com; font-src 'self'; connect-src ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'`. `img-src` solo admite el CDN de Discord para el avatar opcional (D-014): la vista previa no descarga las imágenes del preset, muestra su clave o dominio (D-052). Tauri añade *hashes* y *nonces* a la CSP al empaquetar; Svelte 5 no debería necesitar `'unsafe-inline'` (estilos por CSSOM y Web Animations), lo que se comprueba en E2E buscando violaciones de CSP.

## 11. Rendimiento

- Perfil release: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, `opt-level` `"s"` o `3` según medición. Build con `tauri build --no-bundle` (exe único con el frontend embebido; el *loader* de WebView2 va enlazado estáticamente). Referencia: el «hola mundo» oficial pesa ~2,9 MB; estimación propia 4–9 MB.
- No existe ninguna medición publicada de RAM de una app Tauri sin ventana: el objetivo de 15 MB en bandeja se mide nosotros (memoria privada, no *working set*). Ocultar la ventana no libera nada (issue #16618: ~73 MB), por eso se destruye.
- Runtime `tokio` con 2 hilos de trabajo; plugins mínimos; nada de cachés grandes en el núcleo. La cola del log se limita a 512 líneas: la de `tracing-appender` reserva todas sus casillas al crearse (128 000 por defecto, ~4 MB).
- WebView2 (D-057): servicio de red dentro del proceso principal, sin descargas en segundo plano de Edge y, con ventana opaca, pintado por software sin proceso de GPU (4 procesos en lugar de 6). Con la ventana minimizada, nivel de memoria bajo (`MemoryUsageTargetLevel`).
- Frontend: bundle pequeño (sin librerías de UI ni de animación), CSS de Tailwind purgado, fuente Inter variable autoalojada con `font-display: swap`.
- Ventana invisible hasta `ui_ready`; el benchmark mide ese instante.
- Bandeja: WebView destruida; se mide el proceso propio por separado.

## 12. Estrategia de pruebas (resumen; detalle en TESTING.md desde la fase 3)

| Capa | Herramientas | Puntos de inyección |
|---|---|---|
| Framing, protocolo, validación, plantillas | `cargo nextest`, `proptest`, `insta` | — |
| Limitador, motor, horarios, rotación | Tiempo simulado de `tokio` (`time::pause`) | `Clock`, RNG con semilla |
| Cliente IPC | Servidor simulado y programable (`tests/support`): en memoria con reloj pausado y sobre pipes reales en tiempo real (D-037) | `Connector`, prefijo del pipe, semilla del *jitter* |
| Store | Carpetas temporales, fallos inyectados entre pasos | `DataDir`, escritor de archivos |
| Reglas por proceso | Lista de procesos falsa | `ProcessLister` |
| UI | Vitest + Testing Library, axe | API del núcleo simulada |
| E2E | WebdriverIO + `tauri-driver` | Prefijo del pipe → servidor simulado |
| Rendimiento | `tools/bench` | — |
