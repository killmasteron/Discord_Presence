# TESTING — PresenceForge

Cómo se prueba cada parte y cómo ejecutar las pruebas. Las decisiones que hay detrás están en `DECISIONS.md` (D-037 y D-038).

## Regla de oro

Ninguna prueba automática habla con el Discord real. Los tests usan pipes con un prefijo privado (`\\.\pipe\presenceforge-test-<pid>-<n>-N`) o flujos en memoria. La única ejecución contra Discord es manual (`live-check`, más abajo), con ≥ 15 s entre envíos. La suite de ráfagas de la sonda **no se ejecuta nunca**.

## Órdenes

| Qué | Orden |
|---|---|
| Todo, como la CI | `node "C:\Program Files\nodejs\node_modules\npm\bin\npm-cli.js" run verify` |
| Todo, sin cobertura ni auditorías | `… run verify -- --fast` |
| Tests de Rust | `cargo nextest run --workspace` |
| Solo el núcleo | `cargo nextest run -p presenceforge-core` |
| Cobertura del núcleo (umbral 85 %) | `cargo llvm-cov nextest -p presenceforge-core --fail-under-lines 85 --summary-only` |
| Informe HTML de cobertura | `cargo llvm-cov nextest -p presenceforge-core --html` (en `target/llvm-cov/html`) |
| Regenerar snapshots tras un cambio **revisado** | `$env:INSTA_UPDATE='always'; cargo test -p presenceforge-core --test snapshots` y revisar el diff de `tests/snapshots/` |

## Núcleo Discord (`crates/presenceforge-core`)

| Suite | Dónde | Qué cubre |
|---|---|---|
| Unitarias y `proptest` (1 000 casos por propiedad) | `src/discord/*.rs` | Framing: frames partidos, pegados, enormes, basura y truncados, sin pánicos. Validación: todos los límites de D-009, normalización idempotente, URLs generadas y corrompidas, Unicode. Limitador: nunca más de N envíos en W, espaciado, fondo, rate limit. Backoff: siempre en `[1 s, 30 s]`. |
| Cliente con reloj pausado | `tests/client_sim.rs` | Coalescing, deduplicación, ventana y espaciado, prioridad de fondo, `ERROR 5011` y `CLOSE 4002` (60 → 120 s), rechazo 4000 sin reintento, cambio de Application ID (limpia con acuse y reconecta), sin respuesta en 10 s, frames malformados, `PING`, apagado con y sin tiempo, ≤ 2 handshakes por minuto, pipe 0 ocupado o mudo, Discord ausente con backoff creciente, IDs inválidos fatales, configuración solo más estricta. |
| Pipes reales en tiempo real | `tests/ipc_integration.rs` | Ciclo completo (conectar → set → actualizar → clear → set → Discord se cierra → reconexión → reaplicación, ~25 s), índice 0 ocupado → 1, ID inválido sin bucle, Discord que arranca después, `PING`/`PONG` y apagado. |
| Snapshots | `tests/snapshots.rs` | JSON exacto de `SET_ACTIVITY` para cada preset por defecto y para limpiar. |
| APIs prohibidas | `tests/no_forbidden_apis.rs` | Ningún comando RPC distinto de `SET_ACTIVITY`, ni tokens, ni red, ni APIs de procesos ajenos, en el código, el ejemplo y la UI. |

## Store (`crates/presenceforge-core/src/store`, `library.rs`, `config.rs`, `preset.rs`)

| Suite | Dónde | Qué cubre |
|---|---|---|
| Escritura atómica | `src/store/atomic.rs` | Fallo inyectado tras cada paso (tmp, sync, bak, rename): el archivo anterior nunca se pierde y no quedan temporales. |
| Recuperación | `src/store/mod.rs` | Corrupto → `.bak` → copia diaria → valores por defecto, con aviso y el original apartado; archivos de versiones más nuevas apartados como `*.newer-*`; rotación de 10 copias; límite de tamaño; migraciones en cadena desde cualquier versión. |
| Fixtures v1 | `tests/store_fixtures.rs`, `tests/fixtures/v1` | Archivos guardados por el esquema 1 se leen igual y se vuelven a escribir idénticos. Regenerar solo al crear un esquema nuevo: `$env:PF_WRITE_FIXTURES=1; cargo test -p presenceforge-core --test store_fixtures`. |
| Biblioteca | `src/library.rs` | CRUD, duplicar, reordenar, límites, estados Original/Modificado/Actualización, restablecer uno/todos (propiedad: nunca toca presets del usuario), sincronización de revisiones, ids únicos. |
| `.pfpreset` | `src/store/pfpreset.rs` | Ida y vuelta idéntica, ids regenerados sin choques, errores humanos para cada tipo de archivo inválido, importación todo o nada. |
| Deshacer | `src/store/history.rs` | Deshacer/rehacer, fusión de ediciones del mismo campo en < 1 s, capacidad acotada. |

## Motor (`crates/presenceforge-core/src/engine`, `template.rs`)

| Suite | Dónde | Qué cubre |
|---|---|---|
| Plantillas | `src/template.rs` | Variables, escapes `{{ }}`, variables desconocidas y llaves sin cerrar, `refresh_at`, `{random}` estable por semilla; `proptest`: nunca falla y el escape es reversible. |
| Automatización pura | `src/engine/automation.rs` | Tabla de precedencias, horarios (medianoche, cambio de semana, día entero, solapes por orden, zona horaria), rotación secuencial y aleatoria (`proptest`: nunca repite y recorre todos), intervalo acortado, antirrebote de procesos. |
| Renderizado | `src/engine/render.rs` | Campos desactivados no se envían, modos de tiempo, todos los predeterminados renderizan una actividad válida. |
| Motor completo | `src/engine/tests.rs` | Con tiempo pausado y sin Discord: primer arranque, activar/pausar/desactivar, Application ID por preset, refresco por minuto en segundo plano, rotación, proceso > horario > rotación con antirrebote, presets inválidos nunca se envían, deshacer/rehacer y fusión de ediciones, importar/exportar, estado tras reiniciar, recuperación de archivos corruptos con aviso, estado del cliente hacia la UI, vista previa, modelo de la bandeja. |
| Shell | `src-tauri/src/*.rs` | Argumentos, atajos, conversión de `FILETIME`, desfase horario, Toolhelp32 ve el propio proceso. |

El servidor simulado (`tests/support/mod.rs`) lee los frames con su propio lector, registra cada evento con su instante y responde según un guion. Para comprobar que las pruebas temporales detectan fallos, se desactiva a propósito el limitador: fallan 6 de ellas.

## UI (`src/`)

| Suite | Dónde | Qué cubre |
|---|---|---|
| i18n | `src/lib/i18n/i18n.test.ts` | Mismas claves y longitudes de listas en ES/EN, mismos `{parámetros}`, ningún texto vacío, formato y duraciones. |
| Sincronía con Rust | `src/lib/status.test.ts`, `src/lib/api/tauri.test.ts` | Límites del limitador en la pantalla de Seguridad, cada código de incidencia de `view.rs` traducido, comandos = allowlist de `build.rs` = `main.rs` = capability. |
| Utilidades | `src/lib/api/mock.test.ts`, `src/lib/stores/accent.test.ts` | Núcleo simulado (todos los comandos, deshacer, errores, vista previa), búsqueda sin tildes, orden de campos de `toPreset`, contraste AA del acento. |
| App en Edge | `src/App.browser.test.ts` | axe sin infracciones WCAG 2.1 AA en las 5 vistas, en claro y oscuro, más paleta, asistente, confirmación y onboarding; búsqueda, activar, borrar con deshacer, reordenar con Alt+↓; editor: validación en vivo, variables desconocidas, autoguardado agrupado por campo, máximo 2 botones, Ctrl+Z, sin nombre se guarda el resto, guardado fallido con «Reintentar», `Ctrl+S` con el foco en Etiquetas, cambiar de preset con cambios pendientes; paleta (Ctrl+K, filtrar, Intro, Escape, sin resultados); onboarding completo, Escape no lo cierra y recoge el ID del asistente; idioma. |

`npm test` ejecuta los dos proyectos; `npx vitest run --project unit` o `--project browser` por separado. Los tests de navegador usan el Edge instalado (`channel: 'msedge'`) en modo headless, sin animaciones, sobre el núcleo simulado: nunca el real. `node tools/check-bindings.mjs` (también en `verify` y en la CI) regenera los tipos de `ts-rs` en una carpeta temporal y falla si `src/lib/bindings` no coincide.

Para ver la UI en el navegador con el núcleo simulado: `node node_modules/vite/bin/vite.js` y abrir `http://localhost:1420`.

## E2E contra la release (`tools/e2e`)

```powershell
node tools/e2e/run.mjs
```

Requiere la release compilada (`node node_modules/@tauri-apps/cli/tauri.js build --no-bundle`) y **ninguna PresenceForge abierta**: la instancia única mandaría el segundo arranque a esa. Arranca `presenceforge.exe` con `--data-dir` temporal, `--pipe-prefix \\.\pipe\pf-e2e-<pid>-` y la WebView2 con puerto de depuración (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`), y la maneja con Playwright por CDP (D-053). `tools/e2e/mock-discord.mjs` es un Discord simulado en ese pipe: responde READY al handshake, confirma cada `SET_ACTIVITY` y lo registra todo.

| Paso | Comprueba |
|---|---|
| Onboarding | Application ID (ficticio) y primer preset: llega un handshake `{v:1, client_id}` y un `SET_ACTIVITY` con actividad. |
| Crear y editar | Preset nuevo, nombre y textos; «Guardado», «Listo para enviar» y el texto en la vista previa. |
| Activar desde el editor | Llega su actividad (`details`, `state`); ningún campo fuera de la lista admitida; ≥ 5 s entre envíos. |
| Restablecer | Aviso «N presets restablecidos». |
| Desactivar | Llega `SET_ACTIVITY` con `activity: null`. |
| Reactivar desde la biblioteca | Vuelve la actividad (el limitador la retiene hasta tener hueco en la ventana de 20 s). |
| Cerrar a la bandeja | El proceso sigue vivo y **no** se limpia la presencia. |
| Volver | Una segunda instancia reabre la ventana con el preset activo. |
| Salir (`quit_app`) | Se envía la limpieza y el proceso termina. |
| Final | Solo handshake, `SET_ACTIVITY`, ping o cierre por el pipe; ningún error en la consola de la WebView. |

Importar/exportar no está en la E2E: usa los diálogos nativos de Windows (D-046), que no se pueden manejar por CDP. Lo cubren las pruebas del store (`library.rs`, `store_fixtures.rs`) y la checklist manual.

Resultado del 05/12/2026: 11/11 pasos, 5 `SET_ACTIVITY`, 1 conexión, ~27 s.

Con el mismo arranque (`tools/e2e/launch.mjs`: carpeta temporal, Discord simulado y Application ID ficticio) se generan las imágenes del README: `screenshots.mjs` (capturas) y `demo.mjs` (GIF, con `ffmpeg`). Nunca muestran datos reales.

## Rendimiento (`tools/bench`)

```powershell
powershell -ExecutionPolicy Bypass -File tools\bench\bench.ps1 -Runs 5
```

Mismas condiciones que la E2E (sin otra PresenceForge abierta, `--data-dir` temporal, pipe propio y sin Application ID: no conecta a nada). Mide:

- **Arranque**: desde lanzar el proceso hasta que la ventana «PresenceForge» es visible (mediana de N). La ventana se crea invisible y solo se muestra cuando la UI ha pintado (`ui_ready`), así que equivale a «UI interactiva».
- **RAM con ventana**: memoria del Administrador de tareas (working set privado) del exe y de los procesos `msedgewebview2.exe` cuya línea de órdenes contiene la carpeta temporal. Se anota también la memoria comprometida, que es mucho mayor porque el proceso GPU de WebView2 reserva ~160 MB que no ocupa en RAM (D-054).
- **Minimizada**: tras minimizar y 10 s, la misma suma (WebView2 en nivel de memoria bajo, D-057).
- **Bandeja**: tras `WM_CLOSE` y 10 s, memoria del exe y número de procesos WebView2 (debe ser 0: la ventana se destruye).
- **CPU en bandeja**: tiempo de CPU del exe durante 20 s.

Sale con 1 si falla un presupuesto obligatorio; la RAM con ventana es objetivo.

| Fecha | Equipo | .exe | Arranque (mediana de 5) | RAM con ventana | RAM minimizada | RAM en bandeja | CPU en bandeja |
|---|---|---|---|---|---|---|---|
| 05/12/2026 | Ryzen 5 3600, 16 GB, Windows 10 Home 22H2 (sin Mica) | 3,5 MB | 493 ms (559/493/507/493/491) | 94,9 MB (comprometida 264,8 MB; exe + 6 procesos WebView2) | — | 7,2 MB (comprometida 8,9 MB), 0 WebView2 | 0,00 % |
| 06/12/2026 (D-057) | Ryzen 5 3600, 16 GB, Windows 10 Home 22H2 (sin Mica) | 3,7 MB | 450 ms (531/448/457/450/446) | 69,5 MB (comprometida 101,5 MB; exe + 4 procesos WebView2) | 40,3 MB | 3,4 MB (comprometida 4,6 MB), 0 WebView2 | 0,00 % |
| Presupuesto | | ≤ 15 MB | ≤ 1 s | ≤ 120 MB (objetivo) | ≤ 60 MB (objetivo) | ≤ 15 MB | ≈ 0 % |

## Comprobación manual contra Discord: `live-check`

```powershell
cargo run -p presenceforge-core --example live-check -- --client-id <ID>
```

1. Abre Discord (de escritorio) con «Compartir tu actividad» activado.
2. Ejecuta la orden con el Application ID de tu aplicación del Developer Portal.
3. Responde `s`/`n` a cada comprobación visual en tu perfil. En el paso 5, cierra Discord desde la bandeja («Salir de Discord»), vuelve a abrirlo y espera.
4. Al final se imprime un resumen. Con `--cierre-brusco`, el último paso cierra el pipe sin limpiar, para ver si Discord retira la presencia por sí solo (pregunta 5 de `RESEARCH.md` §14).

Hace 6 envíos y 2 handshakes, siempre con ≥ 15 s entre envíos. No muestra ningún dato de la cuenta.

## Checklist manual en Discord real

Con la release o el ZIP, tu Application ID y Discord de escritorio abierto. Para lo que solo ven los demás (botones), mira tu perfil desde una segunda cuenta o pídeselo a alguien. Marca cada punto:

**Conexión**
- [ ] Al activar un preset, el indicador pasa a «Presencia activa» y la presencia sale en tu perfil.
- [ ] Cerrar Discord del todo (bandeja → Salir) → «Discord no está abierto»; al abrirlo, la presencia vuelve sola.
- [ ] Funciona igual con Discord PTB o Canary (si los tienes).
- [ ] «Desactivar» y «Salir» (bandeja) quitan la presencia en unos segundos.

**Contenido**
- [ ] Cada tipo: Jugando a, Escuchando, Viendo, Compitiendo en.
- [ ] El «Nombre de la actividad» del preset sustituye al de la aplicación; con el campo apagado sale el de la aplicación.
- [ ] «En la lista de miembros mostrar»: nombre, primera línea y segunda línea se ven en la lista de miembros de un servidor.
- [ ] Imagen por clave de asset (subida a tu aplicación) y por URL `https://`; el texto al pasar el ratón.
- [ ] Enlaces de la primera y segunda línea, y botones (desde otra cuenta).
- [ ] Tiempo: desde que se activa, persistente (sobrevive a reiniciar la app), hasta una fecha (cuenta atrás) y hora local.
- [ ] «Reproduciendo» con Escuchando y con Viendo: barra de progreso con la posición inicial elegida; con «Repetir», al llegar al final vuelve a empezar (un envío por vuelta).
- [ ] Los presets incluidos muestran su icono (imagen por URL) y su texto al pasar el ratón.
- [ ] Grupo «2 de 4».
- [ ] Un preset con Application ID propio sale a nombre de esa otra aplicación.

**Automatización y bandeja**
- [ ] Rotación con 2 presets e intervalo de 30 s: cambia sola y nunca más de una vez cada 15 s.
- [ ] Horario que empieza en el minuto siguiente: cambia a su hora.
- [ ] Regla de proceso (p. ej. `notepad.exe`): al abrir el Bloc de notas cambia y al cerrarlo vuelve.
- [ ] Cerrar la ventana la deja en la bandeja con la presencia intacta; un clic en el icono la reabre y el clic derecho abre el menú.
- [ ] Atajos globales de pausa y de siguiente preset desde otro programa.
- [ ] «Iniciar con Windows»: tras reiniciar sesión arranca en la bandeja.

**Datos**
- [ ] Exportar un preset a `.pfpreset`, borrarlo e importarlo (también arrastrando el archivo a la ventana).
- [ ] «Restablecer» un preset incluido y «Restablecer» todos (Ajustes) sin tocar los tuyos.
- [ ] ZIP en otra carpeta: todo se guarda en su `data/` y borrar la carpeta no deja rastro (salvo el inicio con Windows si lo activaste).

### Escritura fuera de `data/` (05/12/2026)

Tras usar el ZIP en modo portable se buscaron carpetas nuevas o modificadas en `%APPDATA%`, `%LOCALAPPDATA%`, `%TEMP%` y claves en `HKCU\Software`: no hubo ninguna. Las de `%APPDATA%\PresenceForge` y `%LOCALAPPDATA%\dev.presenceforge.desktop` existentes eran de ejecuciones anteriores sin modo portable (fechas previas). Solo «Iniciar con Windows» escribe fuera: el valor `PresenceForge` en `HKCU\…\Run` (D-023).
