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

## Justificación de dependencias

Regla: cada crate o paquete npm necesita una línea aquí con su motivo y la alternativa sin dependencia considerada.

**Rust**

| Crate | Dónde | Motivo | Alternativa considerada |
|---|---|---|---|
| `tauri` 2.13 | shell | Ventana con WebView2, IPC con la UI, bandeja, ciclo de vida | Stack fijado por la especificación |
| `tauri-build` 2.8 | shell (build) | Recursos de Windows, ACL de comandos (`AppManifest`) | — |
| `serde` 1 | shell | Serializar los errores de comandos hacia la UI | Ya es dependencia de Tauri: coste cero |
| `tokio` 1 (`time`) | shell | Temporizador de respaldo para mostrar la ventana | Ya es dependencia de Tauri; solo se activa `time` |

El núcleo (`presenceforge-core`) no tiene dependencias todavía: se añaden en la fase 3 con su línea aquí.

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

Herramientas de Rust (no son dependencias del producto): `cargo-nextest`, `cargo-deny`, `cargo-audit`.
