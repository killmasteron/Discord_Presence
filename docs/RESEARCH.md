# RESEARCH — PresenceForge

> Hallazgos de la fase 1 (investigación del 04–05/12/2026) sobre los que se diseña la app. Cada dato lleva su nivel de confianza:
> **[C]** confirmado en fuente oficial o código · **[I]** inferido · **[U]** sin verificar · **[E]** verificado empíricamente contra el cliente real (05/12/2026, §12).
>
> Decisiones derivadas → [DECISIONS.md](DECISIONS.md) · Diseño → [ARCHITECTURE.md](ARCHITECTURE.md)

## 0. Resumen ejecutivo

1. **El camino elegido es el oficial y está documentado.** Desde el 03/04/2026, la página de RPC documenta el «RPC over IPC»: pipe `\\?\pipe\discord-ipc-{n}`, handshake, opcodes [C]. El Social SDK establece Rich Presence «sin autenticación» hablando con el cliente de escritorio por RPC, con solo un Application ID válido [C]. El RPC por WebSocket está deprecado [C]. No hace falta token, OAuth ni aprobación para `SET_ACTIVITY` **[E]**: basta el handshake con un Application ID recién creado.
2. **`SET_ACTIVITY` admite los tipos 0, 2, 3 y 5** (Jugando, Escuchando, Viendo, Compitiendo); Streaming (1) y Custom (4) no [C].
3. **`status_display_type`, `details_url`, `state_url`, `large_url`, `small_url`** existen desde el 17/07/2025 [C].
4. **`name` personalizado** (§4 de la especificación): la documentación se contradice. El Social SDK lo permite desde el 15/10/2025 y lo transmite por RPC al cliente. La comunidad lo ve funcionar por IPC desde octubre de 2025 (antes fallaba) [C/I]. **Verificado [E]: funciona** (perfil con «Jugando a Sonda PresenceForge» usando una app llamada «Presence»).
5. **El código `RATE_LIMITED (5011)` de la especificación no es oficial**: solo figura en una documentación comunitaria. Lo oficial es el cierre `4002 Rate limited` [C]. Límite documentado: 5 actualizaciones cada 20 s; guía heredada oficial: 1 cada 15 s [C].
6. **Las unidades de `timestamps` son ambiguas en la documentación oficial** (ms en la tabla; segundos en los ejemplos de RPC y SDK). **[E]**: el cliente acepta ambos y convierte los segundos a ms; se envían ms.
7. **Las imágenes externas por URL están soportadas oficialmente**, incluidos GIF, WebP animado y AVIF; los assets subidos solo admiten PNG, JPEG y WebP sin animar [C].
8. **Los botones no los ve quien los pone**, solo los demás [C].
9. **Discord mide las longitudes en unidades UTF-16** y una **URL de imagen externa de más de 256 caracteres falla** con `1000 Unknown Error` aunque el esquema admita 300 [E]. Una clave de asset inexistente se descarta en silencio [E].

## 1. Fuentes

| Fuente | URL | Notas |
|---|---|---|
| RPC (incl. «RPC over IPC») | https://docs.discord.com/developers/topics/rpc | La URL antigua `discord.com/developers/docs/...` redirige (301) a esta |
| Objeto actividad | https://docs.discord.com/developers/events/gateway-events#activity-object | |
| Códigos RPC | https://docs.discord.com/developers/topics/opcodes-and-status-codes#rpc | |
| Rich Presence (visión general) | https://docs.discord.com/developers/platform/rich-presence | `/rich-presence/overview` redirige aquí |
| Buenas prácticas | https://docs.discord.com/developers/rich-presence/best-practices | |
| Social SDK · Rich Presence | https://docs.discord.com/developers/discord-social-sdk/development-guides/setting-rich-presence | |
| Social SDK · referencia C++ | https://discord.com/developers/docs/social-sdk/classdiscordpp_1_1Activity.html (y `ActivityAssets`, `ActivityTimestamps`, `ActivityParty`, `ActivityButton`) | Mod. 17/11/2026 |
| Changelog | https://docs.discord.com/developers/change-log | Página única |
| Repo de la documentación | https://github.com/discord/discord-api-docs (`main` @ `0a2391b`, 02/12/2026) | Historial con fechas |
| Esquema `SET_ACTIVITY` | https://github.com/discord/embedded-app-sdk/blob/main/src/generated/schemas.ts | Sincronizado el 27/10/2026 |
| Librería oficial (deprecada) | https://github.com/discord/discord-rpc | Protocolo de cable de referencia |
| Developer Policy | https://support-dev.discord.com/hc/en-us/articles/8563934450327-Discord-Developer-Policy | Regla 12: no suplantar |
| Activity Sharing (soporte) | https://support.discord.com/hc/en-us/articles/7931156448919 | Ajustes que ocultan la actividad |

## 2. Transporte IPC

| Aspecto | Hecho | Conf. |
|---|---|---|
| Ruta Windows | `\\?\pipe\discord-ipc-{n}`; los documentos no fijan el rango; `discord-rpc` y todas las librerías prueban 0–9 en orden | C |
| Varias builds | Stable, PTB y Canary comparten el espacio de nombres; cada cliente abierto toma el siguiente número libre. Se recomienda dejar elegir el pipe | C (`hard-mode.md`) / I |
| Apertura | `discord-rpc`: `CreateFileW` lectura+escritura; `ERROR_FILE_NOT_FOUND` → siguiente; `ERROR_PIPE_BUSY` → `WaitNamedPipeW` y reintento del mismo | C |
| Sondear con `exists()`/metadatos | Puede consumir una instancia del pipe → abrir directamente | I |
| Cabecera | `opcode: u32 LE` + `length: u32 LE` + JSON UTF-8 | C |
| Opcodes | 0 HANDSHAKE · 1 FRAME · 2 CLOSE (desde cualquier lado) · 3 PING · 4 PONG | C |
| Escritura | Cabecera y cuerpo **en una sola escritura**; `hard-mode.md` avisa de que escribir por separado «rompe el pipe». arRPC corta la conexión si el cuerpo no llegó junto con la cabecera | C |
| Tamaño | `discord-rpc`: frame máx. 64 KiB (con cabecera), buffer JSON de 16 KiB. No hay máximo documentado | C |
| Handshake | `{"v":1,"client_id":"<id>"}` → FRAME `DISPATCH`/`READY`. (El ejemplo de la documentación etiqueta mal la longitud: 45 en vez de 40; hay que calcularla siempre) | C |
| READY | `{v, config:{cdn_host, api_endpoint, environment}, user:{id, username, discriminator, global_name, avatar…}}`, sin nonce. **Contiene datos personales: no registrar** | C |
| PING | Responder PONG con el mismo cuerpo | C |
| CLOSE | Cuerpo `{code, message}` | C |
| Reconexión de referencia | `discord-rpc`: backoff 500 ms → máx. 60 s con aleatoriedad, reinicio en READY; reenvía la última presencia | C |
| Al salir | `discord-rpc` cierra el handle sin limpiar ni enviar CLOSE → Discord retira la presencia al caer la conexión | I |
| Límite de conexiones | «2 conexiones RPC por minuto», según fuente no oficial | U |

## 3. Comando `SET_ACTIVITY`

- **Estructura** (cmd, nonce, evt, data, args) [C]. Respuestas emparejadas por `nonce` [C]; `hard-mode.md`: el IPC «devuelve como eco» cada comando [C].
- **Argumentos**: `pid` (entero, id del proceso) y `activity` (objeto actividad) [C].
- **Tipos permitidos**: 0, 2, 3, 5 [C] (los tipos 2, 3 y 5 se añadieron el 25/07/2024).
- **Respuesta**: según el esquema oficial, `data` es la actividad resultante (con `name` y `type` obligatorios; `buttons` como etiquetas; `metadata.button_urls`) o `null` [C].
- **Limpiar**: no está documentado en la página. `discord-rpc` omite `activity`; el esquema acepta `activity` objeto, `null` u omitida [C]. **[E]**: `null` y omitirla limpian; el eco es `null` (V58/V59).
- **Autorización**: la página de RPC sigue diciendo que «cualquier comando» requiere autenticación (error 4006) y aprobación. Pero el Social SDK documenta Rich Presence sin autenticación por RPC en escritorio, y `discord-rpc` envía `SET_ACTIVITY` justo tras el handshake [C]. Conclusión: `SET_ACTIVITY` por IPC es la excepción sin autorización. **[E]**: funcionó con un Application ID recién creado, sin OAuth.
- **Recomendación oficial**: el Social SDK para juegos nuevos. Para una herramienta de presencias, el IPC directo es el mismo mecanismo que usa el SDK, sin dependencias binarias de terceros (ver DECISIONS).

## 4. Modelo de actividad y límites

| Campo | Tipo | Límite | Fuente | Conf. |
|---|---|---|---|---|
| `name` | string | 1–128 | esquema `embedded-app-sdk` | C (aplicación por IPC: U) |
| `type` | int | 0, 2, 3, 5 por RPC | RPC | C |
| `details`, `state` | string | 2–128 | Social SDK / esquema | C |
| `details_url`, `state_url` | URL | 1–256 (2–256 en el SDK) | esquema / SDK | C |
| `status_display_type` | int | 0 Name · 1 State · 2 Details | objeto actividad | C |
| `assets.large_image`, `small_image` | string | 1–300; clave de asset o URL externa | SDK / esquema | C |
| `assets.large_text`, `small_text` | string | 2–128 | SDK / esquema | C |
| `assets.large_url`, `small_url` | URL | 1–256 | esquema | C |
| `party.id` | string | 2–128 | SDK / esquema | C |
| `party.size` | [actual, máx.] | dos números ≥ 0 (SDK: actual ≥ 1; máx. 0 = sin máximo) | esquema / SDK | C |
| `buttons` | array | 1–2; etiqueta 1–32, URL 1–512 | objeto actividad / esquema | C |
| `timestamps.start/end` | int | ms según la tabla; **segundos** en los ejemplos de RPC, Social SDK y Embedded SDK. El SDK convierte valores «pequeños»; arRPC multiplica por 1000 si hay ≤ 10 dígitos | varios | C (contradicción) |
| `secrets`, `instance`, `flags` | — | No se usan (unirse a partidas no aplica) | — | — |
| `url` | string | Solo Streaming (tipo 1, no admitido por RPC) | objeto actividad | C |

**Verificado contra el cliente real [E]** (detalle en §12): todos los límites de la tabla se cumplen tal cual, medidos en **unidades UTF-16**; la imagen admite 300 como clave de asset pero **solo 256 como URL externa**.

**Reglas prácticas encontradas en código ajeno** (contrastadas con la sonda):

- osu! afirma que el cliente rechaza cadenas de < 2 *code points* sin contar espacios y que limita a 128 bytes UTF-8 [I]. **Desmentido [E]**: «   » (3 espacios) se acepta y 128 «é» (256 bytes) también; el límite es de 128 unidades UTF-16.
- Un array `buttons` vacío hace fallar la actualización [C, issue vionya #17]. **[E]**: no en silencio; devuelve `4000 … "buttons" must contain at least 1 items`.
- CustomRP: la cadena `mp:external/...` resultante de una URL externa debe quedar en ≤ 256 caracteres o la actualización falla [I]. **[E]**: URL de 256 aceptada, 257 y 300 → `1000 Unknown Error`. Las URL de adjuntos de la CDN de Discord caducan a las ~2 semanas [I].
- Lachee limita la etiqueta de botón a 31 bytes UTF-8 [C en su código; motivo U].

## 5. Nombre de la presencia (`name`) y `status_display_type`

| Evidencia | Fecha | Dice |
|---|---|---|
| Changelog Social SDK 1.6.12170 | 15/10/2025 | Se puede personalizar el nombre mostrado con `activity.name` [C] |
| Guía Social SDK «Setting the Application Name» | 05/06/2026 | `Activity::SetName` sobrescribe el nombre; admite caracteres no permitidos en el nombre registrado [C] |
| Referencia C++ (`UpdateRichPresence`, `Activity::Name`) | — | «name … cannot be set and will be overwritten» [C, probablemente obsoleta: I] |
| Guía Embedded App SDK | — | No se puede fijar el nombre de la app [C] (otro contexto: OAuth `rpc.activities.write`) |
| jewlexx/discord-presence #137 | 06/2025 y 08/2025 | Probado en el cliente oficial: **no** funciona [C] |
| Lachee/discord-rpc-csharp #279 | 09/10/2025 | «Tested, works» [C] |
| vionya/discord-rich-presence 1.1.0, CustomRP 1.19 | 01/2026 | Añaden el campo `name` [C] |

**Conclusión [E]**: funciona por IPC. La respuesta de `SET_ACTIVITY` devuelve el `name` enviado y el perfil lo muestra (F02, 05/12/2026). Mínimo real: 1 carácter (V13). El Application ID por preset queda como opción avanzada (D-011).

`status_display_type` (17/07/2025): elige qué campo sustituye a `{name}` en la línea de la lista de miembros («Escuchando a {name|state|details}»), para todos los tipos [C]. Un estado personalizado tiene prioridad sobre la actividad en la lista de miembros y en los MD [C, soporte].

## 6. Imágenes

- `large_image`/`small_image`: **clave de asset** subida al Developer Portal o **URL externa**; por el gateway vuelve como `mp:{id}` (proxy de medios) [C].
- Assets subidos: hasta 300 por app, PNG/JPEG/WebP sin animación, claves en minúsculas, ≥ 1024×1024 recomendado [C]. Retardo de propagación tras subirlos: [U].
- URL externas: «cualquier URL de imagen pública, incluidos GIF, WebP animado y AVIF» (documentado el 07/04/2026) [C]. Tamaño y dimensiones máximos: [U]. `http://` sin TLS: [U] (V23).
- Sin imágenes se usan el icono y el nombre de la app [C].

## 7. Tiempo

- Solo `start` → cuenta hacia arriba («transcurrido»); con `end` → cuenta atrás («restante»), aunque haya `start` [C].
- Escuchando o Viendo con `start`+`end` → **barra de progreso** (desde 22/09/2024) [C].
- Los temporizadores pueden superar 24 h [I]. Truco de «hora local»: `start` = medianoche local, reenviado a las 00:00 (CustomRP) [C en su código].
- CustomRP eliminó el modo «sin tiempo» alegando que Discord ya no lo admite [U] → sonda (V-cases sin `timestamps`).

## 8. Botones

- Máx. 2; etiqueta 1–32; URL 1–512 [C]. **Solo los ven los demás**; hay que probarlos con otra cuenta [C]. Abren la URL en el navegador del espectador [C].
- Por el gateway, los demás reciben solo las etiquetas; las URL van en `metadata.button_urls` [C].

## 9. Rate limit y errores

**Límites**

| Afirmación | Producto | Conf. |
|---|---|---|
| 5 actualizaciones cada 20 s | Objeto actividad (gateway) y Game SDK (archivado) | C (aplicación a IPC: I) |
| 1 actualización cada 15 s, con cola que envía la más reciente (aplicado fuera de la librería) | Guía heredada de `discord-rpc` | C |
| Ráfagas → presencia vaciada (2018, «el límite previsto es 1/15») | Issue `discord-api-docs` #668 | C (vigencia: U) |
| Soporte de Discord: mínimo 15 s, cola *latest wins*, no fiarse de los errores | PR jewlexx #154 (de segunda mano) | U |
| Bloqueos de 5–10 min tras cambios rápidos | FAQ de CustomRP | I |

**Códigos de error RPC** (`evt:"ERROR"`, `data:{code,message}`) [C]: 1000 desconocido · 4000 payload inválido · 4002 comando inválido · 4003 guild · 4004 evento · 4005 canal · 4006 permisos · 4007 client ID · 4008 origen · 4009 token · 4010 usuario · 5000 OAuth2 · 5001–5004 (voz/atajos).

**Códigos de cierre RPC** [C]: 4000 client ID inválido · 4001 origen · **4002 rate limited** · 4003 token revocado · 4004 versión · 4005 codificación (más 1000/1003/1006 en las constantes del `embedded-app-sdk`).

**5011**: ausente en todas las fuentes oficiales y en las 6 librerías; solo lo menciona *Discord Userdoccers* (no oficial) como `RATE_LIMITED` [C]. Tratamiento: D-007.

## 9 bis. Changelog relevante (2023–2026)

Del changelog oficial y del historial de `discord-api-docs` [C]:

| Fecha | Cambio | Impacto |
|---|---|---|
| 2023-08-08 | Bots pueden fijar `state` | Ninguno |
| 2024-07-25 | `SET_ACTIVITY` acepta Escuchando (2), Viendo (3), Compitiendo (5) | Tipos de la app |
| 2024-09-22 | Barra de progreso para Escuchando/Viendo con inicio y fin | Vista previa |
| 2025-03-17 / 04-16 | Lanzamiento del Social SDK; 1.1: Rich Presence en escritorio sin gateway | Confirma el camino IPC sin autenticación |
| 2025-05-05 | Social SDK 1.2: botones | — |
| 2025-06-26 | Social SDK 1.4: omite claves nulas o vacías al serializar | Nosotros también |
| 2025-07-17 | URLs clicables (`details_url`, `state_url`, `large_url`, `small_url`) y `status_display_type` | Campos del editor |
| 2025-08-15 | Social SDK 1.5: tipos 2/3/5, URLs y estado configurable | — |
| 2025-10-15/16 | Social SDK 1.6.12170: `activity.name` personalizado; `invite_cover_image` | §5; `invite_cover_image` no se usa (sin invitaciones) |
| 2026-02-10 / 03-09 | Documentación migrada a Mintlify, nuevas URL `docs.discord.com` | Enlaces |
| 2026-04-02/03 | **RPC over IPC documentado**; aviso de beta privada retirado; WebSocket RPC deprecado; se recomienda el Social SDK para juegos | Base del transporte |
| 2026-04-07 | Formatos de imagen: subidas PNG/JPEG/WebP; URL externas incl. GIF, WebP animado, AVIF | §6 |
| 2026-05-04 | Las respuestas RPC «pueden no ser exactamente equivalentes» a la API HTTP | Parseo tolerante |
| 2026-07-28 | Social SDK 1.10: Rich Presence en Android por el mismo «transporte RPC sin autenticación» que escritorio | Confirma §3 |
| 2026-09-17 | Ajustes de privacidad del perfil pueden ocultar actividades | §11 |
| 2026-11-17 | Social SDK 1.11: cambiar el Application ID actualiza la presencia al momento | Coherente con D-012 |

Contexto previo: `discord-rpc` deprecado (29/04/2019); Game SDK archivado (fecha sin verificar).

## 10. Proyectos de referencia: lecciones

| Proyecto | Licencia | Lo aprovechable | Lo que evitamos |
|---|---|---|---|
| hitblast/filthy-rich (Rust, 1.0.9) | MIT | Actor tokio con canal; reenvía la última actividad tras reconectar | `select!` sobre `read_exact` (no es cancel-safe); escrituras partidas; elegir el pipe con `exists()`; sin limitador |
| vionya/discord-rich-presence (Rust, 1.1.0) | MIT | `name`, URLs y `status_display_type` soportados; nunca enviar `buttons` vacío | No lee las respuestas (errores silenciosos); sin tope de tamaño de frame |
| jewlexx/discord-presence (Rust, 3.2.0) | MIT | Cola *latest wins* con 15 s | Respuestas emparejadas por orden; `unwrap_unchecked`, *transmute* de opcodes; sin PING ni CLOSE |
| Lachee/discord-rpc-csharp | MIT | Validación por campo; manejo de CLOSE con código; omite presencias idénticas | Un frame por lectura (frágil) |
| qwertyquerty/pypresence (4.6.2) | MIT | Timeouts de conexión y respuesta | `read(n)` sin bucle |
| OpenAsar/arrpc (3.7.0) | MIT | Cómo un servidor interpreta `SET_ACTIVITY` (botones → `metadata`, segundos → ms) | No es el cliente oficial |
| maximmax42/Discord-CustomRP (1.19.4.1) | MIT | Campo `name` + ID opcional; modos de tiempo (incl. hora local con reanclaje); guía del Developer Portal; `.crp` con asociación de archivo | Telemetría (App Center); llamadas REST para listar assets; proxy propio de imágenes |
| Orphoros/Statusify (Tauri v1) | GPL-3.0 | Interruptor por campo; import/export JSON; tema del sistema | Límites erróneos (20 caracteres); detecta Discord por procesos; vista previa genérica |
| MoYoez/ActivityPing (Tauri 2) | GPL-3.0 | Visor del payload JSON exacto; autotest; JSON versionado con migraciones; escritura atómica con copia `.corrupt` | Servidor externo para imágenes |

No se copia código de ningún proyecto (las licencias GPL-3.0 serían incompatibles con copiarlo).

## 11. Visibilidad y resolución de problemas (para la UI)

- La presencia solo existe con el **cliente de escritorio** (no navegador ni iOS) [C].
- *Ajustes de usuario → Privacidad de actividad → «Compartir mi actividad»*, ajustes por servidor y «Mis servidores» pueden ocultarla [C].
- *Invisible* = desconectado para los demás [C]. Un estado personalizado la tapa en la lista de miembros [C].
- Mods de cliente (Vencord, BetterDiscord) pueden fijar o alterar presencias [I].
- Con varias builds abiertas, puede usarse otro pipe → selector de pipe en Ajustes avanzados [I].
- Renombrar la app en el Developer Portal puede tardar en reflejarse [I].

### Cómo se ve la tarjeta (base de la vista previa)

Según las capturas oficiales de *how-to-get-your-game-seen* [C] e imágenes de la comunidad [I]:

- Panel redondeado oscuro. Cabecera con la etiqueta del tipo («Jugando») y un menú «⋯».
- Imagen grande (~64–72 px, cuadrado redondeado) con la imagen pequeña circular en la esquina inferior derecha, con un anillo del color del fondo.
- Columna de texto: `name` en negrita, `details`, `state` y una fila de tiempo en verde: icono de mando + «0:53» transcurrido, o reloj de arena + «4:50» restante.
- Con party: icono de personas + «(1 de 4)» en la fila del tiempo.
- Botones: hasta 2, a ancho completo, ~40 px, fondo gris secundario.
- *Tooltips* con `large_text`/`small_text`; `*_url` hacen clicables texto o imágenes.
- Escuchando o Viendo con inicio y fin: barra con transcurrido a la izquierda y total a la derecha [I].
- Viendo y Compitiendo: misma estructura con su cabecera [U].

## 12. Verificación empírica

**Herramienta**: `tools/discord-probe/probe.mjs` (ver su README). Autotest contra servidor simulado: ✅ «Autotest OK · 79 casos» (tras retirar los 9 casos de D-028).

**Ejecución real** (05/12/2026, Discord Stable de escritorio en Windows 10, Application ID recién creado sin configurar, pipe `discord-ipc-0`):
- Una conexión por ejecución, solo `SET_ACTIVITY`, **≥ 15 s entre envíos**, 70 envíos en total: **0 fallos de conexión, 0 cierres, 0 rate limits**.
- No se ejecutaron por decisión de riesgo cero y se han retirado de la sonda (D-028): V15 (campo desconocido), V47–V52 (tipos y valores no admitidos), V56–V57 (timestamps negativos o decimales) y la suite `ratelimit`.
- Informes: `tools/discord-probe/results/validation-safe.json` y `features.json`. Los datos del usuario de `READY` están redactados (solo se guardan los nombres de los campos).

### 12.1 Validación (55 casos: 27 aceptados, 28 rechazados)

| Pregunta | Casos | Resultado [E] |
|---|---|---|
| ¿Basta handshake + `client_id`? | todos | **Sí**. Sin autorización ni token |
| Mínimos y máximos de `details`/`state` | V01–V04, V11–V12 | 2–128 exactos. Error `4000` con mensaje de esquema (`"details" length must be at least 2 characters long`) |
| Unidad de medida | V07–V09 | **UTF-16**: 64 emoji (128 unidades) ✓, 65 (130) ✗, 128 «é» (256 bytes) ✓ |
| Espacios | V05–V06 | Se aceptan sin recortar (`"   "`, `"  ab  "` vuelven tal cual) |
| Unicode mixto y RTL | V10 | ✓ |
| `name` | V13–V14 | 1–128; el eco devuelve el `name` enviado |
| `large_text`/`small_text` | V16–V18 | 2–128 |
| Imagen: clave de asset | V19 | 257 caracteres aceptada; como no existe, se descarta en silencio (`assets: {}`) |
| Imagen: URL externa | V20–V22, V60–V61 | 256 ✓ (→ `mp:external/…`); **257 y 300 → `1000 Unknown Error`**; 301 y 513 → `4000` (máx. 300) |
| Imagen `http://` | V23 | ✓ (se convierte a `mp:external/…`) |
| URLs de texto | V24–V33 | URI válida ≤ 256; `http://` ✓; texto que no es URL → `"must be a valid uri"` |
| Botones | V34–V41, V64 | 1–2; etiqueta 1–32 (vacía ✗); URL ≤ 512 y URI válida (sin esquema ✗); `http://` ✓; **array vacío → `4000 "must contain at least 1 items"`**. El eco devuelve solo las etiquetas y las URL en `metadata.button_urls` |
| Party | V42–V46, V62 | `id` 2–128; `size` [2,1], [0,5] y [1,0] aceptados (sin comprobación de coherencia); `size` sin `id` ✓ |
| Timestamps | V53–V55 | Segundos → el eco los devuelve en **ms**; ms tal cual; `end` < `start` aceptado |
| `large_text` sin imagen | V63 | Aceptado (el eco conserva `assets.large_text`) |
| Limpiar | V58–V59 | `activity: null` y `activity` omitida → ✓, eco `null` |

Respuesta de éxito: `data` = actividad resultante con `name` (el de la app si no se envía), `type`, `application_id`, `platform: "desktop"` y `metadata`. El `READY` trae `config` (`cdn_host`, `api_endpoint`, `environment: "production"`) y `user` con `avatar`, `avatar_decoration_data`, `bot`, `discriminator`, `flags`, `global_name`, `id`, `premium_type`, `public_flags`, `username`.

### 12.2 Funciones visibles (15 casos, todos aceptados)

| Caso | Observado por el usuario |
|---|---|
| F02 · `name` personalizado | ✅ El perfil mostró «Jugando a Sonda PresenceForge» (app llamada «Presence») |
| F03–F05 · `status_display_type` en la lista de miembros | ⚪ Aceptado (el eco devuelve `status_display_type`); no observado |
| F06 · URLs clicables | ⚪ Aceptado; necesita una segunda cuenta |
| F07–F08 · Escuchando / Viendo con inicio y fin | ✅ Barra de progreso |
| F09 · Compitiendo | ⚪ Aceptado; no comentado |
| F10–F11 · GIF y WebP animado por URL | ✅ Ambos animados |
| F12 · AVIF por URL | ✅ Se ve (la imagen de prueba es estática) |
| F13 · Cuenta atrás (solo `end`) | ✅ Cuenta atrás visible |
| F14 · Hora local | ⚪ Aceptado; no comentado |
| Botones | ⚪ No verificables sin otra cuenta (Discord no los muestra a quien los pone) |

⚪ = aceptado por Discord pero sin observación visual. Ninguno bloquea el diseño: son detalles de la vista previa que se revisan en la fase 7.

## 13. Tauri 2 y stack

Versiones (crates.io, 04/12/2026): tauri 2.13.0 (28/11/2026, edición 2024, MSRV 1.92) · tauri-build 2.8.0 · wry 0.58.2 · tao 0.38.0 · single-instance 2.5.5 · global-shortcut 2.4.1 · autostart 2.7.0 · opener 2.7.3 · window-state 2.5.1 (MSRV 1.94) · tauri-driver 2.2.0. Hay una rama 3.0.0-alpha: se ignora. Stack web: ver D-025.

### 13.1 Ciclo de vida

| Hecho | Conf. | Fuente |
|---|---|---|
| Al destruirse la última ventana llega `RunEvent::ExitRequested { code: None }`; `app.exit(c)` llega con `Some(c)`; `prevent_exit()` vale para ambos salvo reinicio (`i32::MAX`) | C | docs.rs `RunEvent`; `tauri-runtime-wry` |
| Impedir la salida también frena un cierre normal externo (`taskkill` sin `/F`) | C | tauri #13511 |
| Apagado o cierre de sesión de Windows: tao hace `process::exit(0)` en `WM_ENDSESSION`; no se puede bloquear | C | tao `event_loop.rs` |
| `close()` emite `CloseRequested`; `destroy()` no emite eventos previos (sí `Destroyed`) | C | docs |
| La etiqueta se libera al procesar `Destroyed` (asíncrono) → recrear demasiado pronto da `WindowLabelAlreadyExists` | C | `manager/window.rs` |
| `WebviewWindowBuilder::build` se bloquea en Windows dentro de comandos síncronos y manejadores de eventos | C | docs (wry #583) |
| Ocultar no libera memoria: 72,6 MB → 72,9 MB tras `hide()` (Tauri 2.12.4, Win11); solo `TrySuspend` libera, no expuesto | C | tauri #16618 |
| Al soltar la WebView, wry llama a `controller.Close()`; los procesos de WebView2 terminan al cerrarse todas sus WebViews. Cuánto tardan: U | C/I | wry; Microsoft Learn `ICoreWebView2Environment5` |
| Benchmark oficial windows-latest: «hola mundo» ~2,9 MB, del arranque a la primera llamada 0,46–0,81 s. **No hay cifras de RAM en Windows ni de una app sin ventana** | C | tauri-apps/benchmark_results |
| `tauri::async_runtime::set` permite un runtime tokio más pequeño (el de serie usa un hilo por núcleo) | C | docs.rs |
| macOS: una ventana creada justo tras destruir otra puede ser eliminada por el `Destroyed` tardío; en Windows: U | C/U | tauri #16717 |

### 13.2 WebView2

- **`app.appDirectoriesOverride`** (Tauri 2.12, PR #14620) redirige config, datos, datos locales, `caches/`, `logs/` y el perfil por defecto de WebView2; se puede fijar en tiempo de ejecución con `config_mut()`. No debe apuntar a la carpeta del exe directamente [C] → D-026.
- Sin el override, el perfil va a `%LOCALAPPDATA%\<identifier>\EBWebView` [C]. El `dataDirectory` de la configuración JSON solo admite rutas relativas e ignoraba el valor antes de 2.13 [C]; el método `data_directory(ruta_absoluta)` del builder sí funciona [C].
- `tauri::webview_version()` devuelve error si falta el runtime; si no se comprueba, Tauri muestra su propio diálogo y falla [C]. Bootstrapper Evergreen: `https://go.microsoft.com/fwlink/p/?LinkId=2124703` [C]. Un runtime fijo empaquetado (~180 MB) es incompatible con el objetivo de tamaño.
- Pasar argumentos extra a WebView2 **sustituye** los de wry (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`) [C]; su efecto en memoria es U → no se usan.
- Endurecimiento: devtools desactivadas en release [C]; `browser_accelerator_keys(false)` (2.13) [C]; zoom desactivado por defecto [C]; el menú contextual nativo no se puede desactivar desde Tauri (sí desde JS) [C]; `general_autofill_enabled(false)` no desactiva el guardado de contraseñas [C].

### 13.3 Bandeja, instancia única, atajos, autoarranque

- **Bandeja** (feature `tray-icon`): menú con clic izquierdo y derecho por defecto; `show_menu_on_left_click(false)`; nuevo en 2.13: `show_menu_on_right_click(false)` + `TrayIcon::show_menu()`. `set_title` no existe en Windows. `on_menu_event` del builder es global: registrarlo también en el `Builder` lo ejecuta dos veces [C].
- **single-instance 2.5.5**: «debe ser el primero en registrarse»; mutex con nombre `<identifier>-sim` + ventana oculta; la segunda instancia sale durante el setup del plugin; el callback llega al hilo principal y funciona sin ventanas. El `.expect("no main window")` del ejemplo oficial fallaría con nuestra ventana destruida [C].
- **global-shortcut 2.4.1**: `RegisterHotKey` en ventana oculta propia (funciona sin ventanas); si otra app tiene la combinación: `AlreadyRegistered`/`FailedToRegister` [C].
- **autostart 2.7.0**: intenta HKLM primero y fuerza `StartupApproved\Run` a «activado» [C] → D-023 (implementación propia).

### 13.4 Apariencia

- Los efectos exigen ventana transparente; Mica y Tabbed son solo Windows 11; Acrylic rinde mal al mover/redimensionar en Win10 1903+ y Win11 22000 [C]. **Tauri aplica solo el primer efecto de la lista y no informa si falla** [C] (`vibrancy/windows.rs`). Efectos que se salen de la ventana en Win10: issue #12849 abierto [C].
- Barra de título propia: `decorations: false` + `data-tauri-drag-region` (solo el propio elemento, doble clic maximiza); `shadow: true` da borde de 1 px y esquinas redondeadas en Win11 [C].
- **Snap Layouts** (menú flotante sobre «maximizar»): imposible en Tauri 2 (#4531, bloqueado por WebView2) [C]. `tauri-plugin-decorum` lo simula con Win+Z sintético y está en mantenimiento [C] → descartado (D-024).

### 13.5 Seguridad

- `core:default` es demasiado amplio; `core:window:default` solo tiene lectores e `allow-internal-toggle-maximize` [C]. Lista mínima en ARCHITECTURE §10.
- Tauri solo comprueba permisos de los comandos propios si la app declara su manifiesto (`AppManifest::commands` en `build.rs`) [C]; si no, cualquier comando registrado es invocable desde contenido local.
- CSP: Tauri inyecta *hashes* de scripts y *nonces* de estilos; hay que mantener `connect-src ipc: http://ipc.localhost` [C]. Con un *nonce* presente, `'unsafe-inline'` se ignora [I, spec CSP].
- `freezePrototype` desactivado por defecto; puede romper librerías [C].
- El permiso por defecto de `opener` permite abrir cualquier URL `mailto:`, `tel:`, `http:` o `https:` [C] → no se concede a la UI.

### 13.6 Build, ARM64 y E2E

- `tauri build --no-bundle` → exe único [C]. Perfil de tamaño oficial: `codegen-units=1, lto=true, opt-level="s", panic="abort", strip=true` [C]. Estimación propia: 4–9 MB [I].
- ARM64: herramientas ARM64 de VS + target `aarch64-pc-windows-msvc` [C]. El runner `windows-latest` (Server 2025 + VS2026) incluye el compilador ARM64, así que se puede compilar en cruzado [C]; ejecutarlo requiere el runner `windows-11-arm` (disponibilidad para el repo: U). En este equipo **no** están instaladas las herramientas ARM64.
- E2E: la documentación (25/11/2026) recomienda `@wdio/tauri-service`; para el exe real, `tauri-driver` 2.2.0 + `msedgedriver` de la versión del runtime de WebView2 (`msedgedriver-tool`) [C]. Problemas propios: la instancia única y el cierre a la bandeja mantienen vivo el proceso entre sesiones → modo `--e2e` (D-027) [I].

### 13.7 A medir nosotros (fase 5)

RAM sin ventana (proceso propio, tras cerrarse WebView2) · tiempo hasta que terminan los `msedgewebview2.exe` · arranque en frío con el perfil de WebView2 recién creado · qué se escribe fuera de `data/` · Svelte 5 con la CSP estricta · disponibilidad de `windows-11-arm`.

## 14. Preguntas abiertas y riesgos

1. ~~`name` por IPC~~ → **resuelto [E]: funciona**.
2. ~~Unidad de las longitudes~~ → **UTF-16 [E]**.
3. ~~Unidades de `timestamps`~~ → **ms; los segundos se convierten [E]**.
4. Respuesta real ante el rate limit (silencio, ERROR o CLOSE 4002) → sin verificar por decisión del usuario; el diseño no depende de ello (D-007/D-008).
5. ¿Limpia Discord la presencia al morir el `pid` o al cerrarse el pipe? → prueba manual en la fase 3 (`live-check`).
6. Límite de conexiones por minuto (no oficial) → se respeta por precaución (D-012).
7. Vista de `status_display_type` en la lista de miembros, botones y URLs clicables vistos por otra cuenta → revisión visual en la fase 7.
