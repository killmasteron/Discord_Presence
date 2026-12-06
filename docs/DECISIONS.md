# DECISIONS — PresenceForge

> Registro de decisiones (formato ADR breve). Cada entrada: contexto → decisión → alternativas descartadas → estado. Las que chocan con la especificación original están marcadas con ⚠️ y se comunicaron al usuario.
>
> Estados: **Aceptada** · **Provisional** (pendiente de verificación empírica o de medición) · **Sustituida**.

---

## D-001 · Raíz del repositorio y nombre

La carpeta `Discord_Presence/` es la raíz del repo; el producto se llama **PresenceForge** (`presenceforge.exe`). El árbol de §8 de la especificación es orientativo. — **Aceptada**

## D-002 · Workspace con núcleo sin Tauri ⚠️ (afina §8)

**Contexto.** La especificación pone todo bajo `src-tauri/src/` y exige que el núcleo funcione sin UI y tenga ≥ 85 % de cobertura.
**Decisión.** Workspace Cargo con `crates/presenceforge-core` (Discord IPC, limitador, validación, motor, store, plantillas; **sin dependencia de Tauri**) y `src-tauri` (shell: comandos, ventana, bandeja, atajos).
**Por qué.** Hace demostrable la independencia de la UI, los tests no compilan Tauri (CI más rápida) y la cobertura del núcleo se mide de forma aislada.
**Alternativa descartada.** Un único crate: acopla la lógica a Tauri y encarece los tests. — **Aceptada**

## D-003 · Svelte 5 + Vite sin SvelteKit

La plantilla de `create-tauri-app` usa SvelteKit con `adapter-static`; para una sola ventana sin rutas por URL sobra. Se parte de la plantilla `svelte-ts` de Vite con los ajustes de Tauri (`clearScreen: false`, puerto fijo con `strictPort`, `envPrefix` `TAURI_ENV_*`, `build.target` `chrome105`, ignorar `src-tauri` en el watcher), runes forzados y un router de vistas interno. — **Aceptada**

## D-004 · TypeScript fijado a 6.0.x ⚠️

npm instala hoy TypeScript 7 (el compilador nativo) por defecto, pero `typescript-eslint` y `svelte-check` solo admiten TS < 6.1, y las plantillas oficiales fijan `~6.0.3`. Se fija `typescript ~6.0.3` y se revisa en cada fase. — **Aceptada**

## D-005 · Pruebas de componentes: Vitest en modo navegador en lugar de Playwright CT ⚠️ (cambia §2)

**Contexto.** La especificación pide «Playwright para componentes», pero Playwright 1.59 eliminó `@playwright/experimental-ct-svelte` (la última versión es la 1.58.2, sin soporte de futuro).
**Decisión.** Se usan Vitest + Testing Library (jsdom) para la lógica de componentes y **Vitest en modo navegador con el proveedor Playwright** (`@vitest/browser-playwright` + `vitest-browser-svelte`) para lo que necesite un navegador real (layout, foco, axe). Es la alternativa más cercana: el motor sigue siendo Playwright.
**Alternativa descartada.** Fijar la versión abandonada 1.58.2: deuda segura. — **Aceptada**

## D-006 · Generación de tipos: `ts-rs` + envoltorio tipado propio

**Contexto.** `tauri-specta` genera comandos y eventos, pero sigue en release candidate (`2.0.0-rc.29`, con pines exactos y cambios de API en marcha). `ts-rs` 12 es estable y muy usado, aunque solo genera tipos.
**Decisión.** `ts-rs` en el núcleo (detrás de una feature `ts`) + un módulo `src/lib/api/` pequeño y escrito a mano con `invoke`/`listen` tipados. CI regenera los bindings y falla si hay diferencias.
**Riesgo conocido.** `ts-rs` y `specta` solo soportan `jiff` 0.2 (no la 1.x): los tipos de fecha no se exponen directamente en los bindings (se usan milisegundos `i64`/`u64` y cadenas ISO). — **Aceptada**

## D-007 · El código `RATE_LIMITED (5011)` no existe ⚠️ (corrige §3.3)

**Contexto.** La especificación pide manejar «el error `RATE_LIMITED (5011)`».
**Hechos** (RESEARCH §Errores): 5011 no aparece en la documentación oficial (repos `discord-api-docs` y `embedded-app-sdk`) ni en ninguna de las seis librerías analizadas. Solo lo lista como `RATE_LIMITED` *Discord Userdoccers*, una documentación comunitaria que se declara no oficial (probablemente el origen del dato de la especificación). Lo oficial es el **código de cierre `4002 Rate limited`** (CLOSE del pipe), además de los códigos de error RPC 1000, 4000, 4002–4010 y 5000–5004.
**Decisión.** Se trata como rate limit: (a) CLOSE con código 4002; (b) `evt: "ERROR"` con código 5011 (no oficial, pero inofensivo de contemplar) o con cualquier código que se confirme empíricamente como de límite (la sonda tiene la suite opcional `ratelimit`); (c) mensajes que contengan «rate limit». Las tres vías llevan al estado `RateLimited` con backoff. Como el límite real no está garantizado por las respuestas de Discord, **la protección principal es no acercarse nunca a él** (D-008). — **Aceptada**

## D-008 · Limitador: ventana deslizante estricta + prioridad de fondo + coalescing

**Contexto.** La documentación del objeto actividad y la del Game SDK advierten de 5 actualizaciones cada 20 s. La guía oficial heredada de `discord-rpc` habla de «una actualización cada 15 s», aplicada fuera de la librería (es decir, por Discord). Un soporte de Discord, citado de segunda mano en una PR de `discord-presence`, recomendó también un mínimo de 15 s. CustomRP documenta bloqueos temporales de 5–10 min tras ráfagas.
**Decisión** (en el núcleo, no en la UI):
- **Interactivo** (el usuario activa, cambia o edita): como máximo **3 envíos en cualquier ventana de 20 s** y **≥ 5 s** entre envíos.
- **Fondo** (rotación, plantillas, horarios, procesos): además **≥ 15 s** desde el último envío de fondo. Intervalo mínimo de rotación: **30 s**.
- **Coalescing + deduplicación**: un único estado deseado (*latest wins*); no se envía si coincide con lo enviado.
- **Debounce de edición** del preset activo: 750 ms.
- **Ante rate limit** (D-007): backoff 60 s → 2 → 4 → 8 min (máx. 10 min); se reinicia con el primer envío aceptado.

**Alternativa descartada.** Un token bucket con ráfaga: no garantiza el máximo en *cualquier* ventana salvo con parámetros muy lentos. La ventana deslizante es la variante estricta del mismo principio.
**Verificación.** La suite de ráfaga no se ejecutó por decisión del usuario (riesgo cero). La sonda real trabajó a 1 envío cada ≥ 15 s sin un solo error ni cierre (70 envíos el 05/12/2026). Los valores se quedan conservadores y nunca subirán por encima de 4/20 s. — **Aceptada**

## D-009 · Validación de la actividad con los límites verificados

**Contexto.** La sonda (RESEARCH §12, 05/12/2026) confirmó contra el cliente real los límites del esquema oficial: el cliente valida con mensajes de esquema (`4000: child "activity" fails because …`) y **mide en unidades UTF-16** (64 emoji = 128 unidades → aceptado; 65 → rechazado; 128 «é» = 256 bytes → aceptado). Descubrimientos que no estaban documentados: una **URL de imagen externa de más de 256 caracteres** pasa el esquema (≤ 300) pero falla con `1000 Unknown Error`; una **clave de asset inexistente** se acepta y se descarta en silencio (`assets: {}`); un array `buttons` vacío se rechaza con error explícito; Discord acepta sin recortar textos de solo espacios, `http://` en imágenes, enlaces y botones, `party.size` incoherente (`[2,1]`, `[0,5]`) y `end` anterior a `start`.
**Decisión.** La app es más estricta que Discord donde Discord aceptaría algo que se ve mal:
- Longitudes en **unidades UTF-16** (como Discord), sobre el texto ya recortado. Un texto de solo espacios cuenta como vacío y el campo se omite.
- `details`, `state`, `large_text`, `small_text`: 2–128 · `name`: 1–128 · `party.id`: 2–128.
- URLs de texto (`details_url`, `state_url`, `large_url`, `small_url`): URI válida ≤ 256.
- Imagen: clave de asset 1–300 (en minúsculas, aviso de que debe existir en el Developer Portal porque si no Discord la descarta sin decir nada) o URL externa **≤ 256**.
- Botones: 1–2; etiqueta 1–32; URL válida ≤ 512. Nunca se envía un array vacío.
- `http://` se permite (Discord lo acepta) con un aviso que recomienda `https://`.
- `party.size`: actual ≥ 1 y máx. ≥ actual; `party` sin `size` se permite.
- `timestamps`: `end` > `start` cuando ambos existen.
- `large_text`/`small_text` sin su imagen y `*_url` sin su campo no se envían (Discord los aceptaría pero no se ven).
Los mensajes de error de Discord (código 4000) se muestran tal cual en el visor técnico, además de nuestra traducción. — **Aceptada**

## D-010 · Timestamps en milisegundos

La tabla del objeto actividad dice milisegundos; los ejemplos de RPC y del Social SDK usan segundos. **Verificado (V53/V54):** el cliente acepta ambos y normaliza los segundos a milisegundos en su respuesta (`start: 1796469777` → `1796469777000`). Se envían **milisegundos**, que no dependen de esa conversión. — **Aceptada**

## D-011 · Nombre de la presencia: `name` por preset + Application ID por preset como respaldo

**Contexto (§4).** La documentación oficial se contradice. El Social SDK permite sobrescribir el nombre desde la versión 1.6.12170 (15-10-2025) y lo hace por RPC al cliente de escritorio. La guía del Embedded App SDK y la referencia C++ antigua dicen que no. Las pruebas comunitarias fallaron en junio y agosto de 2025, funcionaron en octubre de 2025, y CustomRP lo ofrece desde enero de 2026.
**Decisión.** El editor expone `name` (interruptor) y `status_display_type`; cada preset puede tener su propio Application ID opcional; el asistente guía la creación de aplicaciones. **Verificado (05/12/2026):** el cliente acepta `name` (1–128), lo devuelve en su respuesta y el perfil mostró «Jugando a Sonda PresenceForge» con un Application ID cuyo nombre es «Presence» (F02). `name` es, por tanto, el camino principal; el Application ID por preset queda como opción avanzada (p. ej. para usar los assets subidos de otra app).
**Política.** La regla 12 de la Developer Policy prohíbe suplantar otras aplicaciones. La UI avisará cuando `name` o las imágenes imiten juegos o marcas reales (los presets «GTA VI» y «X» incluidos), recordando que son de uso personal. — **Aceptada**

## D-012 · Conexión: reconciliación con Application ID por preset

El cliente mantiene una conexión mientras haya un Application ID disponible (el del preset o el global). Si el preset efectivo usa otro ID, limpia la presencia (esperando el acuse), cierra y reconecta. Hay backoff con jitter de 1 s a 30 s para *intentar abrir* el pipe; con Discord cerrado no se establece ninguna conexión. Como una fuente no oficial afirma un límite de 2 conexiones RPC por minuto, además se espacian los **handshakes completados** a ≤ 2 por minuto (ventana deslizante). `CLOSE 4000/4004` es fatal hasta que cambie la configuración. — **Aceptada**

## D-013 · Modos Manual / Automático y precedencia proceso > horario > rotación

Una activación manual manda hasta que el usuario vuelve a Automático o desactiva. En Automático manda la primera fuente que aplique, en el orden proceso > horario > rotación. La pausa limpia la presencia sin olvidar el estado. — **Aceptada**

## D-014 · Datos de Discord del usuario: solo en memoria

El `READY` trae el usuario (id, nombre, avatar). Solo se usa en memoria para la vista previa y nunca se registra ni se persiste. El avatar **no** se descarga de la CDN de Discord salvo que el usuario lo active en Ajustes (desactivado por defecto: ninguna conexión de red no pedida). — **Aceptada**

## D-015 · Nunca llamar a la API REST de Discord, ni siquiera a endpoints sin autenticación

CustomRP lista los assets de una aplicación con un endpoint REST sin autenticación y enruta imágenes por su propio proxy. PresenceForge no lo hace: el usuario escribe la clave del asset o pega una URL. Así se cumple §3.2 en espíritu además de en la letra. — **Aceptada**

## D-016 · Detección de Discord solo por los pipes

No se enumeran ni se inspeccionan procesos de Discord. Para saber si está abierto se abre directamente `discord-ipc-0..9` (sin `exists()`, que puede consumir una instancia del pipe). — **Aceptada**

## D-017 · Herramienta de investigación en Node

`tools/discord-probe/probe.mjs` (Node, sin dependencias) sirvió para la verificación empírica antes de escribir el cliente Rust. No forma parte del producto. En la fase 3 se repiten sus casos clave con un ejemplo Rust (`live-check`) que usa nuestro cliente. — **Aceptada**

## D-018 · Fuentes: Inter variable (solo latín) autoalojada

Inter 4.1 (SIL OFL 1.1): se autoaloja el subconjunto latino del eje de peso (~48 KB, cubre el español) y no se incluyen cursivas. Segoe UI Variable solo existe en Windows 11 y no se redistribuye: figura en la pila de fuentes, pero no se empaqueta. — **Aceptada**

## D-019 · i18n con diccionario tipado propio

`en.ts`/`es.ts` tipados entre sí (una clave que falte es un error de compilación), con el `locale` en `$state` y `Intl` para plurales, números y fechas. Cero dependencias y cambio de idioma sin recargar. Descartadas: `svelte-i18n` (sin publicaciones desde 2024), `typesafe-i18n` (mantenimiento mínimo) y Paraglide (12 dependencias y recarga por defecto). — **Aceptada**

## D-020 · Iconos: `@lucide/svelte` con importación por icono

`lucide-svelte` está deprecado. Se importa icono a icono (`@lucide/svelte/icons/<nombre>`). Lucide v1 no incluye iconos de marcas: no se necesitan. — **Aceptada**

## D-021 · Tema con variables CSS y Tailwind v4 CSS-first

Los colores reales viven en variables (`:root`, `[data-theme=dark]`). Se exponen con `@theme inline` y la variante `dark` con `@custom-variant`. «Seguir sistema» usa `matchMedia`; el acento personalizado se fija en tiempo de ejecución y sus tonos se derivan con `color-mix()`. — **Aceptada**

## D-022 · Persistencia del estado de ventana propia (no `tauri-plugin-window-state`)

`tauri-plugin-window-state` 2.5.1 guarda `.window-state.json` en la carpeta de configuración de la app (que sí seguiría a `appDirectoriesOverride`), pero solo escribe al salir de la app o con `save_window_state` explícito, exige Rust 1.94 y no sabe nada de nuestro ciclo «destruir a la bandeja». La geometría (posición, tamaño, maximizada, monitor) se guarda en `state.json` antes de cada `destroy()` y se valida contra los monitores actuales al recrear (si quedó fuera de pantalla, se centra). Son ~60 líneas sin dependencia. — **Aceptada**

## D-023 · Inicio con Windows: implementación propia en `HKCU\…\Run`

`tauri-plugin-autostart` 2.7.0 (vía `auto-launch` 0.6.1) intenta primero **HKLM** y solo cae a HKCU si se deniega el acceso (si alguna vez se ejecuta elevado, se registra para todos los usuarios) y además fuerza `StartupApproved\Run` a «activado», anulando la decisión del usuario en el Administrador de tareas. Se escribe el valor en HKCU directamente (~30 líneas): permite detectar si el exe se movió y mostrar, sin tocarlo, si el usuario lo desactivó en el Administrador de tareas. Desactivado por defecto; el README avisa de que hay que desactivarlo antes de borrar la carpeta. — **Aceptada**

## D-024 · Ventana: destruir al cerrar a la bandeja; Mica solo en Windows 11

Ocultar la ventana no libera la memoria de WebView2 (issue de Tauri #16618: 72,6 MB → 72,9 MB tras `hide()`; solo `TrySuspend`, no expuesto por Tauri, libera algo). Se destruye y se recrea; al soltar la WebView, wry llama a `controller.Close()` y Microsoft documenta que los procesos de WebView2 terminan cuando se cierran todas sus WebViews. Mica en Windows 11 (build ≥ 22000) con ventana transparente; en Windows 10, ventana opaca con fondo sólido sin Acrylic. La elección se hace en Rust porque Tauri aplica solo el primer efecto y no informa del fallo.

**Limitación**: el menú flotante de **Snap Layouts** sobre un botón «maximizar» propio no es posible en Tauri 2 (issue #4531, «won't be implemented for v2», bloqueado por WebView2). La alternativa de `tauri-plugin-decorum` simula Win+Z con pulsaciones sintéticas y está en mantenimiento: descartada. Se aceptan Win+Z, Win+flechas y el ajuste al borde. — **Aceptada** (las cifras de RAM se miden en la fase 5; si el objetivo de 15 MB no se alcanza, se documenta con las dos métricas)

## D-025 · Versiones base (verificadas el 04-12-2026)

Rust 1.100.1 (edición 2024; `rust-version = "1.92"` en el workspace) · Tauri 2.13.0 (MSRV 1.92; wry 0.58.2, tao 0.38.0) · tauri-build 2.8.0 · plugins `single-instance` 2.5.5 y `global-shortcut` 2.4.1 · `tauri-driver` 2.2.0 · `@tauri-apps/cli` y `@tauri-apps/api` 2.13.0 · Svelte 5.60.2 · Vite 8.4.1 · `@sveltejs/vite-plugin-svelte` 7.3.3 · Tailwind CSS 4.3.5 · TypeScript ~6.0.3 (D-004) · Vitest 5.1.2 · ESLint 10 · ts-rs 12.0.1 · `@lucide/svelte` 1.87.0 · Node 24.12 en local (Node 26 es la LTS activa; Vitest 5 exige ≥ 22.12).
Riesgos de duplicados: Tauri 2.13 usa el crate `windows` ^0.62, así que se usa la misma serie (o `windows-sys`) para no compilar dos copias. `@wdio/tauri-service` solo es compatible con WebdriverIO 9. — **Aceptada** (se revalida al crear el esqueleto)

## D-026 · Carpeta de datos portable con `appDirectoriesOverride`

Tauri 2.12 añadió `app.appDirectoriesOverride`, que redirige configuración, datos, datos locales, cachés, logs y el perfil por defecto de WebView2 (no el `dataDirectory` de cada ventana). En modo portable se fija en tiempo de ejecución a `Root(<exe>/data)` (nunca a la carpeta del exe directamente, por el aviso de seguridad de la documentación), de modo que nada de Tauri ni de WebView2 escribe fuera de `data/`. Fuera del modo portable, nuestro store usa `%APPDATA%\PresenceForge` (§7 de la especificación) y Tauri conserva sus rutas por defecto: WebView2 en `%LOCALAPPDATA%\<identifier>`, que es local (no itinerante), lo adecuado para cachés. Descartado: `dataDirectory` en la configuración JSON (solo acepta rutas relativas a `%LOCALAPPDATA%`). — **Aceptada** (lo que el sistema escriba fuera de `data/` se audita con Process Monitor en la fase 8)

## D-027 · E2E con `tauri-driver` contra el exe de release

La documentación oficial (25/11/2026) recomienda ahora `@wdio/tauri-service`, cuyo modo por defecto compila un plugin de pruebas dentro de la app. Para probar el exe real se usa su modo `external` (o WebdriverIO directo) con `tauri-driver` 2.2.0 y el `msedgedriver` que corresponda a la versión del runtime de WebView2 (`msedgedriver-tool`), no al Edge del runner. La app acepta `--e2e` (o una variable de entorno) que desactiva la instancia única, sale al cerrar la ventana y usa una carpeta de datos temporal; la bandeja y los atajos se prueban en Rust. — **Aceptada**

## D-028 · La sonda no envía nada fuera del contrato de `SET_ACTIVITY`

**Contexto.** La sonda incluía casos con un campo desconocido (V15), tipos no admitidos (V47–V50), valores fuera de enumeración en `status_display_type` (V51–V52) y timestamps negativos o decimales (V56–V57). El usuario pidió riesgo cero y la §3.2 de la especificación prohíbe campos no aceptados por `SET_ACTIVITY`.
**Decisión.** Esos 9 casos no se ejecutaron contra Discord y se han eliminado de la sonda: la app nunca los generaría (el modelo de Rust no puede representarlos). Toda ejecución real usa ≥ 15 s entre envíos. — **Aceptada**

## D-029 · npm: se usa el npm 11 que trae Node, sin tocar el global

**Contexto.** En el equipo de desarrollo hay un npm 8.15.1 instalado globalmente en `%APPDATA%\npm`; el lanzador de Node lo prefiere sobre el npm 11.6.2 que trae Node 24.
**Decisión.** No se modifica el entorno del usuario: las órdenes se lanzan con `node "C:\Program Files\nodejs\node_modules\npm\bin\npm-cli.js"`, y `tools/verify.mjs` reutiliza el npm con el que se le invoca (`npm_execpath`). El lockfile es v3 (npm ≥ 7). La CI usa el npm de `actions/setup-node`. Actualizar o borrar el npm global queda como recomendación al usuario. — **Aceptada**

## D-030 · Repositorio git local; la CI espera a que exista un remoto

`git init -b main` en la raíz, sin commits hasta que el usuario los pida. `.github/workflows/ci.yml` está listo, pero solo se ejecutará cuando el repositorio se publique en GitHub (decisión pendiente del usuario). Mientras tanto, `npm run verify` ejecuta localmente los mismos pasos. — **Aceptada**

## D-031 · Tauri sin `dynamic-acl` ni features de Linux

Las features por defecto de `tauri` 2.13 incluyen `dynamic-acl` (permite añadir capabilities en tiempo de ejecución), `x11` y `dbus`. Se desactivan (`default-features = false`, `features = ["wry", "compression", "common-controls-v6"]`): no se añaden permisos en tiempo de ejecución, `removeUnusedCommands` puede podar con exactitud y el binario adelgaza. — **Aceptada**

## D-032 · Dependencias del núcleo IPC

`presenceforge-core` usa `tokio` (solo `io-util`, `macros`, `net`, `rt`, `sync`, `time`), `serde` + `serde_json` y `thiserror`. Las cuatro ya estaban en el árbol de Tauri, así que el binario no gana crates nuevos. En pruebas se usan `proptest` (sin las features por defecto, solo `std`) e `insta` (sin features). La cobertura se mide con `cargo-llvm-cov` y el componente `llvm-tools` del toolchain fijado. **Alternativa descartada:** un crate de Discord RPC existente (`discord-rich-presence`, `discord-presence`). No limitan la frecuencia en el núcleo, no validan con los límites verificados y algunos permiten otros comandos RPC. El cliente propio tiene unas 900 líneas y está probado de punta a punta. — **Aceptada**

## D-033 · Cliente: actor que reconcilia lo deseado con lo confirmado

Un único actor de `tokio` es dueño del pipe y compara la presencia **deseada**, que llega por un buzón *latest wins* (`Mutex` + `Notify`), con la **confirmada** por Discord, que es lo que acusó en la conexión actual. Detalles:
- Hay como máximo un comando en vuelo.
- Lo deseado que se repite no se envía (deduplicación).
- Si el limitador hace esperar, al vencer se envía lo deseado en ese momento (*coalescing*).
- Una actividad rechazada con `ERROR` (p. ej. 4000) no se reintenta hasta que cambie.
- Si se rechaza una limpieza, se cierra la conexión.
- `CLOSE 4000/4004` y el error 4007 del handshake son fatales para ese Application ID (D-012).
- El limitador **no** se reinicia al reconectar.
- Tras `READY` se reaplica lo deseado, respetando el limitador.
- El estado se publica en un `watch` con `state`, `user` (solo en memoria, D-014), `rejection` y `confirmed`.

**Prioridad.** Si alguna petición pendiente fue interactiva, el envío se trata como interactivo.

**Fondo (refinamiento de D-008).** Los envíos de fondo esperan ≥ 15 s desde el último envío **de cualquier tipo**. Es más estricto que «desde el último de fondo».

**Esperas máximas.**
- `READY` y escritura: 5 s.
- Respuesta a un comando: 10 s. Sin respuesta, la conexión se da por perdida y se reconecta.

**Reconexión.** Backoff de 1 s a 30 s, con un *jitter* de hasta −20 % generado por `SplitMix64`, cuya semilla se puede inyectar en las pruebas.

**Configuración.** `ClientConfig` y `LimiterConfig` solo pueden **endurecer** los valores de producción. Cualquier ajuste más laxo se ignora. — **Aceptada**

## D-034 · Pipes: apertura directa e índices 0–9 sin sondeo previo

Cada índice se abre directamente con `ClientOptions::open`.
- `NotFound`: se pasa al siguiente índice.
- `ERROR_PIPE_BUSY` (231): hasta 3 reintentos de 50 ms y después el siguiente índice.
- Un pipe que se abre pero no completa el handshake en 5 s, o que responde con otra cosa: se prueba el siguiente.

El cliente es genérico sobre el trait `Connector`, así que las pruebas usan pipes con otro prefijo o flujos en memoria y nunca abren `discord-ipc-N`. — **Aceptada**

## D-035 · Apagado: limpiar con acuse sin saltarse el limitador

`DiscordClient::shutdown(límite)` envía `SET_ACTIVITY` con `activity: null` y **espera el acuse** antes de cerrar. Si el limitador no da turno dentro del límite, cierra el pipe sin enviar nada: el limitador nunca se salta, ni siquiera al salir. Soltar el cliente sin `shutdown` aborta el actor y cierra el pipe. Que Discord retire la presencia al cerrarse el pipe (o al morir el `pid`) es la pregunta 5 de `RESEARCH.md`; la responde el usuario con `live-check --cierre-brusco`. — **Aceptada, pendiente de verificación**

## D-036 · Validación de URLs, timestamps y `party`

**URLs.**
- Subconjunto estricto de RFC 3986: solo `http`/`https` y caracteres ASCII.
- No se admiten credenciales (`usuario@`).
- El host debe ser un nombre DNS válido, una IPv4 o una IPv6 entre corchetes (comprobada con `Ipv6Addr`).
- Puerto 1–65535 y `%XX` bien formados.
- Un valor de imagen se trata como URL si empieza por `esquema:` (salvo `mp:`, que es el prefijo de los assets de Discord). Si no, es una clave de asset.

**Timestamps.** En ms, entre `10_000_000_000` (por debajo, 10 cifras se confundirían con segundos, V53) y `253_402_300_799_999` (31/12/9999).

**`party.size`.** Se limita a `i32::MAX`.

**Caracteres de control.** Se rechazan en todos los textos. — **Aceptada**

## D-037 · Pruebas del cliente IPC

**Servidor simulado** (`tests/support`).
- Lee los frames con su **propio** lector, para no compartir errores con el decodificador probado.
- Registra cada evento con su instante.
- Responde según un guion: `READY`, `ERROR`, `CLOSE`, silencio, `PING` o bytes crudos.

**Con reloj pausado** (`client_sim.rs`). Sobre flujos en memoria se prueba la lógica temporal con los valores reales: minutos de backoff que pasan al instante. Antes de cerrar la fase se hizo una prueba de mutación: con el limitador desactivado, fallan 6 pruebas.

**En tiempo real** (`ipc_integration.rs`). El reloj pausado de `tokio` no es compatible con E/S real, así que las pruebas con pipes con nombre **reales** (prefijo único por prueba) van en tiempo real y con los límites de producción. El ciclo completo tarda unos 25 s.

**Snapshots.** Los de `insta` fijan el JSON exacto de los presets por defecto. Esos presets se definen de forma provisional en `tests/snapshots.rs` y pasarán a ser los predeterminados del store en la Fase 4.

**Cobertura.** `cargo llvm-cov` exige ≥ 85 % de líneas del núcleo en `verify` completo y en la CI. — **Aceptada**

## D-038 · `live-check`: comprobación manual contra el Discord real

`cargo run -p presenceforge-core --example live-check -- --client-id <ID>` usa el cliente de producción con un espaciado **más estricto: 15 s entre envíos**. Recorre en unos 2 minutos:
1. Mostrar.
2. Actualizar.
3. Limpiar.
4. Mostrar.
5. Cerrar y reabrir Discord (reaplicación).
6. Salida ordenada.

Pide confirmación visual en cada paso y no muestra ningún dato de la cuenta. Hace 6 envíos y 2 handshakes en total. `--cierre-brusco` sustituye el paso 6 por cerrar el pipe sin limpiar, para responder a la pregunta 5 de RESEARCH. — **Aceptada**


## D-039 · Store: documentos JSON versionados con recuperación en cadena

`config.json`, `presets.json` y `state.json` llevan `"schema"`. Al leer: JSON → migraciones puras `N → N+1` sobre `serde_json::Value` (`store::Document::migrations`) → deserialización estricta. Si falla, el archivo **se aparta sin borrarlo** (`*.corrupt-<ms>`; si es de una versión más nueva, `*.newer-<ms>`, para no pisarlo al guardar) y se prueba `*.bak` → la copia diaria más reciente → valores por defecto, con un aviso legible. Escritura: `*.tmp` → `sync_all` → copia del actual a `*.bak` → `rename`, con inyección de fallos en cada paso en los tests. Copias diarias en `backups/<archivo>-AAAAMMDD.json` (fecha UTC), se guardan las 10 más recientes; si fallan, el guardado sigue. Lectura limitada a 8 MiB. Fixtures reales del esquema 1 en `tests/fixtures/v1`: no se editan nunca; un cambio de formato exige migración y fixtures nuevas.

## D-040 · Presets: plantilla con interruptores e identidad de los predeterminados

Un preset guarda una **plantilla** (`ActivityTemplate`: cada campo con `enabled` + valor, que se conserva al desactivarlo) más título, etiquetas, favorito y Application ID opcional. Los límites de Discord se aplican al texto ya renderizado; aquí solo hay límites estructurales generosos (256 UTF-16 por texto, 512 por URL). Ids `p_` + 16 hex aleatorios (únicos en la biblioteca). Los predeterminados llevan `BuiltinRef{key, rev, base}`: `base` es la huella FNV-1a del contenido original, de modo que «Modificado» se calcula comparando la huella actual con `base`, sin guardar copias. Al subir `rev` en una versión nueva de la app, los no modificados se actualizan solos; los modificados quedan como «actualización disponible». Un predeterminado borrado no reaparece solo (`builtinsSeen`), solo con «Restablecer todos». `update` nunca acepta un `BuiltinRef` del exterior (no se puede «fabricar» un predeterminado). Límites: 1 000 presets en la biblioteca.

## D-041 · `.pfpreset` y deshacer

`.pfpreset` = `{format: "presenceforge.presets", schema: 1, exportedAt, presets: [{title, tags, appId?, activity}]}`. Importar valida todo antes de tocar nada (≤ 1 MiB, ≤ 500 presets, `deny_unknown_fields`, límites de cada campo), regenera los ids, nunca importa favoritos ni la marca de predeterminado y es todo o nada. El Application ID es público, pero exportarlo es opcional. Deshacer/rehacer: instantáneas `Arc` del documento anterior a cada cambio, 50 pasos, ediciones del mismo campo en < 1 s se funden en un paso.

## D-042 · `ts-rs` como feature opcional del núcleo

Los tipos que cruzan a la UI derivan `ts_rs::TS` solo con la feature `ts` (la usa la generación de `src/lib/bindings`; el exe no la compila). `PresetId` implementa `serde` a mano (en lugar de `try_from`/`into`) para que `ts-rs` lo vea como `string` sin avisos.


## D-043 · `unsafe` solo en `src-tauri/src/platform.rs`

El lint del workspace prohíbe `unsafe`; se permite únicamente en `platform.rs`, que envuelve APIs documentadas de Windows con búferes propios: zona horaria (`SystemTimeToTzSpecificLocalTimeEx`), idioma (`GetUserDefaultUILanguage`), procesos (Toolhelp32: solo nombres de ejecutable; jamás se abre un proceso ni se lee su memoria), registro (`HKCU\…\Run` para el inicio con Windows; `HKLM` y `StartupApproved` solo se leen), `ShellExecuteW` para abrir URLs `https://` ya validadas y `MessageBoxW` para avisar de que falta WebView2 y, desde D-057, `SetMemoryUsageTargetLevel` de WebView2. Cada bloque lleva su comentario `SAFETY`.

## D-044 · Motor: estado bajo `Mutex` + un bucle de temporizadores

En lugar de un actor con un `enum` de mensajes y `oneshot` por orden, el motor guarda su estado (`Core`) en un `Mutex` y expone métodos síncronos (`EngineHandle`): cada orden muta, llama a `Core::apply` (resolver → renderizar → validar → deseado) y, **fuera del bloqueo**, entrega lo deseado al cliente de Discord y emite los eventos. Un único bucle asíncrono despierta en el siguiente instante relevante (rotación, frontera de minuto si hay horarios, refresco de plantilla, sondeo de procesos, guardado pendiente; nunca más de 60 s) o al cambiar el estado del cliente. El guardado agrupa los cambios durante 400 ms y, si falla, reintenta a los 5 s con un aviso. Todo lo externo se inyecta (reloj, zona horaria, destino de la presencia, eventos, lista de procesos), así que el motor se prueba entero con el tiempo de tokio pausado.

Reglas de la automatización: en Automático, proceso > horario > rotación; si nada aplica, no hay presencia (no se recurre al preset manual). Las reglas por proceso necesitan 2 lecturas iguales para cambiar. Un horario con inicio = fin cubre el día entero; si fin < inicio, la parte de después de medianoche pertenece al día anterior. La rotación aleatoria nunca repite el preset anterior. Activar otra vez el preset ya activo reinicia su tiempo. `{counter}` cuenta activaciones (se guarda en `state.json`); `{random}` es estable durante una activación.

## D-045 · Argumentos `--data-dir` y `--pipe-prefix`

Además de `--tray`, el exe acepta `--data-dir <carpeta>` (fuerza esa carpeta en modo portable) y `--pipe-prefix <prefijo>` (prefijo completo del pipe: conecta a `<prefijo>N`, p. ej. `\\.\pipe\pf-e2e-123-0`, en lugar de `\\?\pipe\discord-ipc-N`). Existen para las pruebas E2E y los benchmarks, que así nunca tocan el Discord real ni los datos del usuario. Un prefijo distinto solo puede apuntar a otro pipe: no amplía lo que la app hace.

## D-046 · Diálogos de archivo con `rfd` desde Rust; arrastrar y soltar en Rust

Importar/exportar abre el diálogo nativo desde Rust (`rfd`, sin `tauri-plugin-dialog` ni permisos de `fs` para la UI) y escribe con la escritura atómica del store. Soltar archivos `.pfpreset` sobre la ventana se gestiona en Rust (`DragDropEvent`), que solo lee archivos de ≤ 1 MiB con esa extensión. Consecuencia: el arrastrar y soltar HTML5 dentro de la WebView no está disponible; reordenar la biblioteca se hace con el puntero/teclado (fase 6).

## D-047 · Backend simulado de la UI (`src/lib/api/mock.ts`)

La UI habla con el núcleo a través de una interfaz `Backend` (`invoke` + `listen`, con los eventos tipados). Dentro de Tauri es `@tauri-apps/api`; fuera (Vite en el navegador y los tests) es un núcleo simulado en memoria con los mismos comandos, deshacer y eventos. Su vista previa es **deliberadamente simplificada**: la validación de verdad solo existe en Rust y la UI siempre la pide (`render_preview`); el simulado reproduce lo justo para que la UI muestre errores, avisos y variables desconocidas.

## D-048 · Tests de UI en Edge real (Vitest Browser Mode) en lugar de jsdom

Dos proyectos de Vitest: `unit` (Node: i18n, textos de estado, utilidades, núcleo simulado, contraste) y `browser` (Vitest Browser Mode con Playwright sobre el **Edge del sistema**, el mismo Chromium que WebView2). La app entera se monta con `vitest-browser-svelte` sobre el núcleo simulado y se audita con `axe-core` (WCAG 2.1 A/AA) en todas las vistas, temas claro y oscuro, y diálogos. Se descartaron jsdom y Testing Library: jsdom no calcula estilos, así que axe no puede medir contraste, y un navegador real prueba foco, teclado y CSS de verdad. No se descarga ningún navegador (`channel: 'msedge'`). Además, unos tests leen el código de Rust para que la UI no se desincronice: límites del limitador (pantalla de Seguridad), códigos de incidencia (traducciones) y comandos (allowlist).

## D-049 · Contraste del acento y del rojo destructivo

El acento lo elige el usuario, así que el relleno de botones y chips (`--accent-fill`) se calcula: se oscurece el acento hasta un 30 % para que el texto blanco llegue a 4,5:1; si no basta (acentos claros), el texto pasa a casi negro. Un test lo comprueba con la paleta incluida y casos extremos. El rojo de las acciones destructivas es fijo (`#c42b1c`, el del botón cerrar de Windows), con contraste AA en ambos temas.

## D-050 · Editor: borrador local y autoguardado agrupado

El editor trabaja sobre una copia del preset. Cada cambio programa un guardado a los 150 ms con `editKey` = el campo editado, de modo que una ráfaga sobre el mismo campo es un único paso de deshacer (D-041); cambiar de campo guarda el anterior en el acto. Si el preset cambia fuera (deshacer, bandeja, importación) y no hay cambios pendientes, el borrador se recarga. La vista previa se pide al núcleo con 140 ms de retardo y se refresca cada 30 s por `{time}`/`{date}`. `Ctrl+Z` dentro de un campo de texto es el deshacer nativo del campo; fuera, el de la biblioteca (antes guarda lo pendiente). Sin título se guarda el resto con el título anterior; si guardar falla, el editor lo dice y ofrece «Reintentar». El plazo es corto porque cerrar la ventana (X, Alt+F4) la destruye sin esperar a la UI; la X y «Salir» de la paleta guardan antes de cerrar.

## D-051 · Borrar sin preguntar, con «Deshacer»

Borrar un preset no abre un diálogo: se borra y aparece un aviso con «Deshacer» (el núcleo guarda 50 pasos). Solo «Restablecer» un predeterminado pide confirmación con un diálogo propio, porque descarta cambios del usuario. Mientras hay un diálogo abierto, el resto de la ventana queda `inert`.

## D-052 · Sin estilos en línea; imágenes de la vista previa sin descargar

La CSP (`style-src 'self'`) no admite atributos `style` en el marcado: las animaciones van en clases y los valores dinámicos por CSSOM (`style.setProperty`). La vista previa **no descarga** las imágenes de los presets (claves de asset o URLs): muestra un hueco con la clave o el dominio, para que la app siga sin hacer peticiones de red; la única excepción es el avatar opcional de D-014.

## D-053 · E2E con Playwright por CDP, no WebdriverIO + `tauri-driver`

La E2E maneja el exe release real a través del puerto de depuración de WebView2 (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=N`) con el Playwright que ya usan los tests de navegador (D-048). WebdriverIO + `tauri-driver` añadiría tres dependencias y necesitaría un `msedgedriver` de la misma versión exacta que la WebView2 instalada, que cambia sola con Windows Update. El puerto solo existe en la E2E (la variable la pone el script); la app no lo abre nunca por sí misma. El Discord simulado es un servidor de named pipe en Node con el mismo protocolo que el de las pruebas de Rust.

## D-054 · La «RAM» de los presupuestos es la del Administrador de tareas

WebView2 son 6 procesos; su memoria comprometida (~265 MB) la infla el proceso GPU, que reserva ~160 MB que no ocupa en RAM. El presupuesto se mide como lo ve el usuario: working set privado de todos los procesos de la ventana (~95 MB). `tools/bench` anota las dos cifras.

## D-055 · `--pipe-prefix` y `--data-dir` siguen en la release, pero solo con destinos locales

La E2E, el benchmark y las capturas prueban la release real, así que los argumentos no pueden quedar detrás de `debug_assertions`. Para que un acceso directo manipulado no lleve la app a un pipe o una carpeta de otro equipo, el shell exige un pipe local (`\\.\pipe\…` o `\\?\pipe\…`, sin más barras) y una carpeta absoluta que no sea UNC. Si no se cumple, la app **no arranca** (nunca cae al Discord real con otro destino).

## D-056 · «Reproduciendo»: barra de progreso con `start` y `end`

Discord dibuja una barra de progreso cuando una actividad «Escuchando» o «Viendo» trae inicio y fin (comprobado en Discord real, F07–F08 de la sonda). El modo `progress` envía `start = activación − posición` y `end = start + duración`, sin campos nuevos. Con «repetir», el motor programa un refresco al final de cada vuelta y envía la siguiente como cambio automático, así que pasa por el espaciado de 15 s; la duración mínima de 30 s deja como mucho un envío cada 30 s. Con otro tipo de actividad Discord muestra una cuenta atrás, y el editor lo avisa con un botón para pasar a «Escuchando».

## D-057 · Menos memoria: cola del log y WebView2

Medido con `tools/bench` y por proceso (working set privado). Cambios, sin tocar el comportamiento:

- **Cola del log**: `tracing-appender` reserva e inicializa su cola entera al crearse (128 000 líneas, ~4 MB que no se liberan). Se limita a 512 líneas con pérdida (nunca bloquea). Bandeja: 7,2 → 3,4 MB.
- **WebView2, argumentos propios** (repiten los de wry, que se sustituyen): `NetworkServiceInProcess2` (la app no navega; −1 proceso, ~5 MB), `--disable-background-networking` y `--disable-component-update` (descargas de Edge que una UI local no usa; además, menos tráfico). Con ventana opaca (Windows 10 o sin Mica) también `--disable-gpu --in-process-gpu`: pintado por software dentro del proceso principal, sin proceso de GPU (~20 MB). Con Mica se mantiene la GPU porque compone la transparencia y no se puede probar en este equipo. CPU con la barra de progreso animándose: 0,7 % de un núcleo.
- **Minimizada**: `MemoryUsageTargetLevel = Low` (un runtime de WebView2 antiguo sin esa interfaz lo ignora) y `Normal` al restaurar, vía `webview2-com` (la versión que ya usa Tauri) en `platform.rs`. No se usa `TrySuspend`: congelaría los temporizadores y eventos de la UI.
- Descartado tras medir: `--js-flags=--lite-mode`, `--max-semi-space-size`, `--enable-low-end-device-mode` (sin efecto) y sacar el almacenamiento del proceso aparte (no se puede). El montón de JS de la UI es de ~4 MB y no crece al navegar.

Resultado (Ryzen 5 3600, Windows 10): con ventana 98 → 69 MB (memoria comprometida 271 → 102 MB), minimizada ~40 MB, bandeja 7,2 → 3,4 MB; arranque 518 → 450 ms. — **Aceptada**

## D-058 · Imágenes por URL en la vista previa

Revisa D-052. La vista previa puede cargar las imágenes `https://` de los presets con el ajuste «Cargar las imágenes por URL en la vista previa» (activado por defecto a petición del usuario: la URL la pega él y espera verla; se puede desactivar, y entonces el editor ofrece «Cargarlas» junto a la vista previa). En el archivo solo se escribe `showImages: false`, para que los archivos del esquema 1 sigan sin cambios. La CSP pasa a `img-src 'self' data: https:` y las imágenes se piden con `referrerpolicy="no-referrer"`; si una falla, vuelve el hueco con el dominio. Las claves de asset siguen sin mostrarse: haría falta la API REST (D-015).

Discord guarda una URL externa como `mp:external/<firma>/https/<host>/<ruta>` con el `?` codificado (`%3F`). Lanyard (lanyard-profile-readme) rehace la URL quitando el prefijo y pide `…/ruta%3Fq%3D…`, que el servidor no reconoce (404): las URL con parámetros se ven en Discord, pero no en Lanyard. No se puede arreglar desde aquí sin un proxy propio; el editor avisa en el campo cuando la URL lleva `?`. — **Aceptada**

## D-059 · Iniciar la rotación pasa a automático

La rotación solo actúa en modo automático (proceso > horario > rotación), y activar un preset a mano pasa a manual: con el interruptor encendido la rotación no hacía nada sin avisar. Ahora iniciarla (en Automatización o con el botón del panel de estado) pasa también a automático; detenerla vuelve a manual si no quedan horarios ni reglas por proceso activos. Si la lista está vacía, la rotación queda encendida a la espera y empieza al elegir el primer preset. Activar un preset a mano la detiene, como antes. — **Aceptada**

## Justificación de dependencias

Regla: cada crate o paquete npm necesita una línea aquí con su motivo y la alternativa sin dependencia considerada.

**Rust**

| Crate | Dónde | Motivo | Alternativa considerada |
|---|---|---|---|
| `tauri` 2.13 | shell | Ventana con WebView2, IPC con la UI, bandeja, ciclo de vida | Stack fijado por la especificación |
| `tauri-build` 2.8 | shell (build) | Recursos de Windows, ACL de comandos (`AppManifest`) | — |
| `serde` 1 | shell | Serializar los errores de comandos hacia la UI | Ya es dependencia de Tauri: coste cero |
| `tokio` 1 (`time`) | shell | Temporizador de respaldo para mostrar la ventana | Ya es dependencia de Tauri; solo se activa `time` |
| `tokio` 1 (`io-util`, `macros`, `net`, `rt`, `sync`, `time`) | núcleo | Pipes con nombre asíncronos, actor del cliente, temporizadores del limitador | Ya está en el árbol de Tauri; hilos y E/S bloqueante a mano complicarían cancelar esperas (D-032) |
| `serde` 1, `serde_json` 1 | núcleo | JSON exacto de `SET_ACTIVITY` y lectura tolerante de respuestas | Ya están en el árbol de Tauri |
| `thiserror` 2 | núcleo | Errores tipados con mensajes en español | Ya está en el árbol de Tauri; a mano son decenas de `impl Display` |
| `proptest` 1.7 (`std`) | núcleo (dev) | Pruebas de propiedades: framing, validación, limitador, backoff | Bucles con un generador propio: menos casos y sin reducción del fallo |
| `insta` 1.43 | núcleo (dev) | Snapshots del JSON enviado por preset | Cadenas esperadas a mano en el test: más difíciles de revisar |
| `ts-rs` 12 (opcional, feature `ts`) | núcleo | Tipos TypeScript generados desde Rust (D-006, D-042) | Tipos escritos a mano: se desincronizan |
| `tauri` feature `tray-icon` | shell | Icono y menú de la bandeja | — |
| `tauri-plugin-single-instance` 2 | shell | La segunda instancia enfoca o recrea la ventana de la primera | Mutex con nombre propio + canal: reinventar el plugin oficial |
| `tauri-plugin-global-shortcut` 2 | shell | Atajos globales registrados desde Rust | `RegisterHotKey` a mano con su propia ventana de mensajes |
| `rfd` 0.18 (sin features) | shell | Diálogos nativos de abrir/guardar `.pfpreset` (D-046) | `tauri-plugin-dialog` (usa `rfd` y añade permisos para la UI) |
| `tracing` 0.1, `tracing-subscriber` 0.3, `tracing-appender` 0.2 | shell | Logs con rotación diaria (7 archivos) en `data/logs` | `eprintln!` a un archivo: sin rotación ni niveles |
| `windows` 0.62 | shell | APIs de Windows de D-043 (ya está en el árbol de Tauri) | `windows-sys` (más `unsafe` a mano) |
| `webview2-com` 0.39 | shell | Nivel de memoria de WebView2 al minimizar (D-057); ya está en el árbol de Tauri | Ninguna: Tauri no expone `MemoryUsageTargetLevel` |
| `serde_json` 1 | shell | Serializar eventos | Ya está en el árbol |
| `tempfile` 3 | núcleo (dev) | Carpetas temporales para probar el store | Carpetas a mano en `%TEMP%`: limpieza frágil |

**npm**

| Paquete | Tipo | Motivo |
|---|---|---|
| `@tauri-apps/api` | runtime | `invoke` hacia los comandos de Rust |
| `@lucide/svelte` | runtime | Iconos (D-020), importados uno a uno |
| `svelte`, `vite`, `@sveltejs/vite-plugin-svelte` | build | Stack fijado |
| `tailwindcss`, `@tailwindcss/vite` | build | Stack fijado (D-021) |
| `typescript` ~6.0, `@tsconfig/svelte`, `@types/node` | build | TypeScript estricto (D-004); tipos de Node solo para tests y herramientas |
| `@tauri-apps/cli` | build | `tauri build`/`dev`/`icon` sin instalar nada global |
| `eslint`, `@eslint/js`, `typescript-eslint`, `eslint-plugin-svelte`, `eslint-config-prettier`, `globals` | calidad | Lint con reglas de tipos y de Svelte (incl. prohibir `{@html}`, `fetch`, `localStorage`) |
| `prettier`, `prettier-plugin-svelte` | calidad | Formato |
| `svelte-check` | calidad | Tipos en componentes |
| `vitest` | tests | Tests del frontend (D-005) |
| `@fontsource-variable/inter` | runtime (build) | Inter variable autoalojada (D-018); Vite copia solo el subconjunto latino |
| `@vitest/browser-playwright`, `playwright` | tests | Vitest Browser Mode sobre el Edge del sistema (D-048); no descarga navegadores |
| `vitest-browser-svelte` | tests | Montar componentes Svelte 5 en el navegador de los tests |
| `axe-core` | tests | Auditoría de accesibilidad WCAG 2.1 AA (D-048) |

Herramientas de Rust (no son dependencias del producto): `cargo-nextest`, `cargo-deny`, `cargo-audit`, `cargo-llvm-cov` (con el componente `llvm-tools`).
