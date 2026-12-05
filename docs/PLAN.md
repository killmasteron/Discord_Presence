# PLAN — PresenceForge

> Plan de ejecución por fases con criterios de aceptación medibles. Cada fase termina **en verde** (compila y pasa todas sus pruebas) y con un resumen: qué se hizo, qué tests pasan, qué decisiones se tomaron y qué debe verificar el usuario en Discord real.
>
> Documentos relacionados: [RESEARCH](RESEARCH.md) · [ARCHITECTURE](ARCHITECTURE.md) · [DECISIONS](DECISIONS.md)

## Estado

| Fase | Nombre | Estado |
|---|---|---|
| 1 | Investigación, arquitectura y plan | ✅ Cerrada (sonda ejecutada contra Discord real el 05/12/2026) |
| 2 | Esqueleto (workspace, Tauri 2 + Svelte 5, calidad, CI) | ✅ Cerrada (app probada por el usuario el 05/12/2026) |
| 3 | Núcleo Discord IPC (transporte, protocolo, validación, limitador, servidor simulado) | ⏸ Pendiente |
| 4 | Store (presets, config, migraciones, escritura atómica, restablecer, import/export, deshacer) | ⏸ Pendiente |
| 5 | Motor y shell (activación, rotación, horarios, procesos, plantillas, bandeja, atajos, instancia única, autoarranque, cierre a bandeja) | ⏸ Pendiente |
| 6 | UI completa (sistema de diseño, vistas, vista previa, i18n, accesibilidad, onboarding, asistente) | ⏸ Pendiente |
| 7 | E2E, benchmarks y optimización | ⏸ Pendiente |
| 8 | Documentación, revisión independiente y empaquetado | ⏸ Pendiente |

## Reglas transversales (todas las fases)

- Nada de `unwrap()`/`expect()`/`panic!` en código de producción (lint `clippy::unwrap_used`, `expect_used`, `panic` a nivel *deny* fuera de tests).
- Nada de TODO/FIXME pendientes en entregas (check en CI con `rg`).
- Cada crate y cada paquete npm nuevo se justifica en `DECISIONS.md` antes de añadirse.
- Ninguna de las prohibiciones de §3.2 de la especificación: test `no_forbidden_apis` desde la fase 3.
- Los documentos de `docs/` se actualizan en la misma fase en la que cambia lo que describen.

---

## Fase 1 — Investigación, arquitectura y plan

**Objetivo.** Diseñar sobre hechos verificados (documentación oficial actual + cliente real), no sobre suposiciones.

**Entregables**
- `docs/RESEARCH.md`: protocolo IPC, `SET_ACTIVITY`, modelo de actividad y límites, `name`/`status_display_type`, URLs, imágenes, rate limit, códigos de error, changelog 2023–2026, proyectos de referencia, Tauri 2 y stack.
- `docs/ARCHITECTURE.md`, `docs/PLAN.md`, `docs/DECISIONS.md`.
- `tools/discord-probe/`: sonda de verificación empírica sin dependencias + autoprueba contra servidor simulado.

**Criterios de aceptación**
- [x] Documentos anteriores escritos y enlazados entre sí.
- [x] `node tools/discord-probe/probe.mjs --self-test` → «Autotest OK».
- [x] Ejecución real de la sonda (subconjunto seguro, D-028) con resultados volcados en `RESEARCH.md §12` (05/12/2026).

**Verificación del usuario:** ejecutar la sonda (instrucciones en `tools/discord-probe/README.md`) y comprobar visualmente los casos F01–F14.

---

## Fase 2 — Esqueleto y CI

**Objetivo.** Proyecto compilable con todas las herramientas de calidad configuradas y en verde desde el primer día.

**Entregables**
- Workspace Cargo (edición 2024, resolver 3): `crates/presenceforge-core` (lógica sin dependencia de Tauri) + `src-tauri` (shell).
- Frontend Svelte 5 (runes) + TypeScript estricto + Vite + Tailwind CSS v4, sin SvelteKit.
- Configuración de calidad: `[workspace.lints]` (clippy pedantic razonable + `unwrap_used`/`expect_used` deny), `rustfmt.toml`, `deny.toml`, ESLint 10 (flat), Prettier, `svelte-check`, `.editorconfig`, `.gitignore`.
- Tauri: `tauri.conf.json` con CSP estricta, `capabilities/` mínimas, `build.rs` con lista explícita de comandos permitidos, identificador y metadatos.
- Ventana mínima con barra de título propia (arrastrar, minimizar, maximizar, cerrar).
- `.github/workflows/ci.yml` (`windows-latest`): fmt, clippy, deny, audit, nextest, svelte-check, eslint, prettier, vitest, build `--no-bundle`, artefacto.
- Script `npm run verify` que ejecuta localmente lo mismo que CI.

**Criterios de aceptación**
- [x] `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`, `cargo audit` limpios (una excepción justificada en `.cargo/audit.toml`: `chrono`, que no se compila).
- [x] `cargo nextest run --workspace` verde: 6 tests, incluido `no_forbidden_apis` (código, árbol de dependencias real por objetivo y `package.json`).
- [x] `npm run check` (svelte-check, 0 errores/0 avisos), `npm run lint`, `npm run format:check`, `npm test` verdes (4 tests: el puente con Tauri y la coherencia comandos ↔ allowlist ↔ capability).
- [x] `npm run tauri build -- --no-bundle` produce `presenceforge.exe` que abre la ventana (título y ventana visibles comprobados al arrancar).
- [x] Tamaño del exe de esqueleto: **1,97 MB** (presupuesto 15 MB). Memoria inicial con ventana: proceso propio 4,6 MB privados; 6 procesos WebView2 ≈ 162 MB privados (por encima del objetivo de 120 MB → se trabaja en la fase 5).
- [x] `npm run verify` reproduce la CI en local (todo en verde, 05/12/2026). La CI aún no se ha ejecutado: espera a que exista el repositorio en GitHub (D-030).

**Prerrequisitos del usuario:** ninguno bloqueante. El npm global antiguo no se toca (D-029); el repositorio es local hasta que el usuario decida publicarlo (D-030).

---

## Fase 3 — Núcleo Discord IPC

**Objetivo.** Cliente IPC propio, robusto y probado, con limitador en el núcleo.

**Entregables**
- `discord::protocol` (opcodes, frames, comandos, eventos, errores tipados con `thiserror`), `discord::transport` (named pipes tokio, enumeración 0–9, `ERROR_PIPE_BUSY`), `discord::client` (actor: handshake, READY, PING/PONG, CLOSE, reconexión con backoff exponencial + jitter 1 s→30 s, reaplicación de la última presencia), `discord::activity` (modelo + validación + serialización), `discord::limiter` (ventana deslizante + espaciado mínimo + coalescing + backoff ante rate limit).
- Servidor de named pipe simulado y programable (handshake válido/inválido, READY, eco, errores, cierre, reinicio, PING, ocupación del índice 0).
- Test `no_forbidden_apis`.
- Ejemplo `live-check` (Rust) que repite contra Discord real los casos clave de la sonda usando NUESTRO cliente.

**Criterios de aceptación**
- [ ] Framing: frames partidos, pegados, enormes (rechazo), basura, desconexión a mitad → sin pánicos, errores tipados.
- [ ] Validación: todos los límites confirmados en `RESEARCH.md`, URLs, >2 botones, timestamps imposibles, Unicode/emoji/RTL; `proptest` (≥ 1 000 casos por propiedad).
- [ ] Snapshots `insta` del JSON exacto enviado para cada preset por defecto.
- [ ] Limitador: propiedad «nunca más de N envíos en cualquier ventana W», coalescing devuelve siempre el último estado, deduplicación, backoff ante rate limit (tiempo simulado).
- [ ] Integración con el servidor simulado: conectar → set → actualizar → clear → «Discord se cierra» → reconexión → reaplicación; índice 0 ocupado → usa el 1; client_id inválido → estado de error sin bucle de reintentos.
- [ ] Cobertura de líneas del módulo `discord` ≥ 85 % (`cargo llvm-cov`).

**Verificación del usuario:** `cargo run -p presenceforge-core --example live-check -- --client-id <ID>` y confirmar que la presencia aparece, se actualiza y se limpia; cerrar y reabrir Discord y comprobar que se reaplica.

---

## Fase 4 — Store

**Objetivo.** Persistencia portable, versionada y a prueba de cortes.

**Entregables**
- Resolución de carpeta de datos (portable si existe `data/` o `portable.flag` junto al exe; si no, `%APPDATA%\PresenceForge`).
- `config.json`, `presets.json`, `state.json` con campo `schema`; migraciones v1→vN sobre JSON; escritura atómica (tmp + flush + rename) con `.bak` y copias rotativas.
- Presets por defecto embebidos (Claude Code, GTA VI, X, + 6–8 genéricos) con clave estable y versión; estado «Original/Modificado»; restablecer uno / todos sin tocar los del usuario.
- Importar/exportar `.pfpreset` (JSON con esquema validado, límite de tamaño, IDs regenerados).
- Historial de deshacer/rehacer del documento de presets (instantáneas acotadas).

**Criterios de aceptación**
- [ ] Migraciones probadas con fixtures de cada versión.
- [ ] Archivo corrupto → recuperación desde `.bak`/copia y aviso; nunca se pierde el archivo original en un fallo simulado entre pasos de escritura.
- [ ] Restablecer predeterminados no modifica presets de usuario (test de propiedad).
- [ ] Import/export ida y vuelta idéntico; rechazo de archivos inválidos con error humano.
- [ ] Cobertura de `store` ≥ 85 %.

---

## Fase 5 — Motor y shell de escritorio

**Objetivo.** El núcleo funciona sin UI: activación, automatización y vida en la bandeja.

**Entregables**
- Actor `engine`: modos Manual/Automático, precedencia proceso > horario > rotación, rotación (secuencial/aleatoria, mínimo forzado), horarios semanales, reglas por proceso (Toolhelp32, debounce), plantillas `{time}`, `{date}`, `{uptime}`, `{random:a|b}`, `{counter}`… con refresco respetando el limitador.
- Bandeja (cambio rápido de presets, pausar, abrir, salir), atajos globales configurables, instancia única, inicio con Windows opcional (HKCU Run, aviso si el exe se movió).
- Cierre a bandeja **destruyendo** la ventana/WebView y recreándola al abrir; detección de WebView2 ausente con diálogo nativo y enlace oficial.

**Criterios de aceptación**
- [ ] Tests del motor con reloj simulado: rotación, horarios (cambio de día, solapes), precedencias, debounce de procesos.
- [ ] Con la ventana cerrada, la presencia sigue activa, la rotación continúa y la bandeja responde.
- [ ] Medición: procesos `msedgewebview2.exe` del perfil de la app desaparecen tras cerrar a bandeja; RAM en bandeja medida y anotada (objetivo ≤ 15 MB).
- [ ] Segunda instancia enfoca/recrea la ventana de la primera.

---

## Fase 6 — UI completa

**Objetivo.** Interfaz premium, accesible y bilingüe.

**Entregables**
- `src/lib/design/tokens.css` (colores, espaciados, radios, sombras, tipografía, movimiento) antes de cualquier componente.
- Vistas: Biblioteca, Editor (+ vista previa en vivo perfil/popout, oscuro/claro), Automatización (rotación, horarios, procesos), Ajustes, Seguridad.
- Onboarding de 3 pasos, asistente de Application ID, paleta de comandos `Ctrl+K`, atajos (`Ctrl+S`, `Ctrl+Z/Y`, `Ctrl+D`, `Supr`), toasts, diálogos de confirmación con deshacer, estados vacíos ilustrados, skeletons.
- i18n ES/EN tipado; temas oscuro/claro/sistema + acento; Mica en Windows 11 con fallback sólido en Windows 10.

**Criterios de aceptación**
- [ ] Vitest + Testing Library en cada componente del editor y su validación en vivo.
- [ ] axe sin violaciones en todas las vistas (claro y oscuro).
- [ ] Navegación completa con teclado; `prefers-reduced-motion` respetado.
- [ ] Revisión de UI por subagente independiente y hallazgos resueltos.

---

## Fase 7 — E2E, rendimiento y optimización

**Entregables**
- E2E WebdriverIO + `tauri-driver` contra el servidor de pipe simulado: crear, editar, previsualizar, activar, restablecer, importar/exportar, cerrar a bandeja y volver.
- `tools/bench`: arranca la release, mide arranque hasta UI interactiva, RAM con ventana y en bandeja; falla si se superan los presupuestos.

**Criterios de aceptación** (presupuestos de la especificación §6)
- [ ] `.exe` ≤ 15 MB · arranque ≤ 1 s · RAM con ventana ≤ 120 MB (objetivo) · RAM en bandeja ≤ 15 MB · CPU en reposo ≈ 0 %.
- [ ] Resultados anotados en `docs/TESTING.md` con fecha, equipo y método.

---

## Fase 8 — Documentación, revisión y empaquetado

**Entregables**
- README en español (capturas, guía del Application ID, seguridad, FAQ), `docs/SECURITY.md`, `docs/TESTING.md` (incluye checklist manual), docs actualizados.
- Revisión final independiente (seguridad + UX + código) por subagente; hallazgos resueltos.
- ZIP portable x64 (y ARM64 si es viable): `PresenceForge.exe` + `data/`.

**Criterios de aceptación:** la «Definición de terminado» de la especificación (§10) completa.

---

## Acciones que dependen del usuario

| Cuándo | Acción |
|---|---|
| Fase 1 | Crear una aplicación en el Developer Portal, abrir Discord y ejecutar (o dejarme ejecutar) la sonda |
| Fase 2 | (Opcional) Actualizar o borrar el npm global antiguo (D-029); decidir si se publica el repositorio en GitHub para activar la CI (D-030) |
| Fase 2/8 | (Opcional) Instalar «MSVC v143+ ARM64 build tools» para compilar ARM64 en local; si no, solo en CI |
| Fases 3–8 | Checklists de verificación manual en Discord real (incluye mirar la presencia desde una segunda cuenta) |
