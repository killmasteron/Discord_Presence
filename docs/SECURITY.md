# Seguridad

Lo mismo que la pantalla **Seguridad** de la app, con más detalle técnico. La versión corta: PresenceForge habla con Discord igual que un juego con Rich Presence y no hace nada más.

## Qué hace

- **Habla con Discord solo por el canal local oficial**: el named pipe `\\?\pipe\discord-ipc-0` … `discord-ipc-9` que abre el Discord de escritorio en tu PC. Es el mismo mecanismo que usan los juegos, los reproductores de música o la extensión de VS Code.
- **Envía un único tipo de mensaje, `SET_ACTIVITY`**, con la actividad que tú defines. Para quitarla manda `SET_ACTIVITY` con `activity: null`. Con el handshake envía el `client_id`, que es el Application ID de tu propia aplicación del Developer Portal.
- **Valida cada campo antes de enviarlo**, con los límites que comprobamos contra Discord (`RESEARCH.md` §12): longitudes en UTF-16, URLs, como mucho 2 botones y solo los tipos admitidos (Jugando, Escuchando, Viendo, Compitiendo). Lo que no pasa la validación no sale del equipo.
- **Respeta un límite propio más estricto que el de Discord**, en el núcleo y no en la UI:
  - como mucho 3 envíos cada 20 s y al menos 5 s entre dos envíos;
  - los cambios automáticos (rotación, horarios, procesos) van como mucho uno cada 15 s;
  - si editas muchas veces seguidas, solo se envía el último estado;
  - ante un aviso de límite de Discord, espera con *backoff*;
  - al salir, la limpieza (`activity: null`) también pasa por el limitador: si no cabe en los 3 s de cierre, la app cierra el pipe sin enviarla y Discord retira la presencia al ver la conexión cerrada.
- **Se reconecta sola** si Discord se cierra, con espera exponencial (1 s → 30 s) y *jitter*, y vuelve a poner la última presencia.
- **Guarda tus datos solo en tu equipo**: en la carpeta `data/` junto al exe (modo portable) o en `%APPDATA%\PresenceForge`. El Application ID no es un secreto: es el identificador público de tu aplicación.

## Lo que nunca hace

- **No pide, lee ni guarda tu token, tu contraseña ni tu sesión de Discord.** Usar el token de una cuenta de usuario (self-bot) es lo que viola las normas de Discord y lleva a baneos; PresenceForge no lo necesita.
- **No usa la API web de Discord** (`discord.com/api`) ni el Gateway, y no envía tus datos a ningún servidor. La única petición de red posible es el **avatar opcional**, que se descarga del CDN de Discord si activas «Mostrar mi avatar» en Ajustes. Desactivado por defecto.
- **No modifica Discord.** No inyecta código, CSS ni DLLs, no lee su memoria, sus archivos ni su `Local Storage`/`leveldb`, y no depende de *client mods*.
- **No automatiza tu cuenta.** No envía mensajes ni reacciones y no cambia tu estado personalizado.
- **No envía telemetría** ni analíticas, y no busca actualizaciones.

## Cómo se garantiza

| Garantía | Cómo |
|---|---|
| Solo `SET_ACTIVITY` | El protocolo del núcleo solo sabe construir ese comando (`protocol.rs`). La E2E comprueba que por el pipe no pasa nada más. |
| Nada prohibido en el código | El test `no_forbidden_apis` recorre todo el código y falla si aparecen tokens, cabeceras `Authorization`, el Gateway, la API REST, `leveldb`, `Local Storage`, las APIs de leer o escribir memoria de otros procesos, clientes HTTP o WebSocket, `fetch(` o cualquier comando RPC distinto de `SET_ACTIVITY`. |
| Sin red desde la UI | CSP estricta: `connect-src` solo admite el IPC de Tauri; `img-src` admite `https:` para el avatar (solo si el usuario lo activa, D-014) y las imágenes por URL de la vista previa (activado por defecto y desactivable en Ajustes, D-058). La UI no tiene permisos de sistema de archivos, shell ni HTTP. |
| Límite de frecuencia | El limitador vive en el núcleo; lo prueban tests con reloj simulado y ráfagas de cambios (`limiter.rs`, `ipc_integration.rs`). |
| Pruebas sin Discord real | Ningún test automático habla con Discord. Usan un pipe simulado con prefijo propio (`docs/TESTING.md`). |
| Dependencias | `cargo deny` y `cargo audit` en la CI. Cada dependencia está justificada en `DECISIONS.md`. |

## Riesgo para tu cuenta

Rich Presence por el canal local es la vía oficial que Discord ofrece para esto, y no automatiza tu cuenta de usuario, que es lo que prohíben sus normas. Ningún programa de terceros puede prometer un «riesgo imposible» frente a otra plataforma. Lo que sí puede hacer es no tocar ninguna de las vías por las que Discord sanciona, y PresenceForge no toca ninguna.

## Marcas en los presets incluidos

Los presets de ejemplo («Claude Code», «GTA VI», «X (Twitter)»…) traen **iconos propios del proyecto** (un degradado con un glifo genérico de [Lucide](https://lucide.dev), licencia ISC), nunca logos de las marcas. Los PNG están en `assets/presets/` del repositorio y el preset los enlaza por URL: **los descarga Discord, no la app**, que sigue sin conectarse a nada. Puedes cambiarlos por tus propios assets del Developer Portal o por otra URL. Los presets son para uso personal: los nombres y las marcas pertenecen a sus dueños.

## Informar de un problema

Si encuentras algo que contradiga este documento, abre una incidencia en el repositorio o escribe al autor. No incluyas tu token ni datos de tu cuenta; nunca hacen falta.
