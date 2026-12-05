# Sonda IPC de Discord (herramienta de investigación)

Script sin dependencias (Node ≥ 18) que verifica **contra tu cliente real de Discord** qué campos y límites acepta hoy `SET_ACTIVITY`. Sirve para documentar en `docs/RESEARCH.md` hechos comprobados y no suposiciones. **No forma parte de la app.**

## Qué hace y qué no

- ✅ Solo abre el pipe local oficial `\\?\pipe\discord-ipc-N`, se identifica con un **Application ID público** y envía `SET_ACTIVITY`. Es el mismo mecanismo que usa cualquier juego.
- ✅ Al terminar (o con Ctrl+C) **limpia la presencia**. Si se cerrara de golpe, Discord la limpia solo porque el `pid` del proceso desaparece.
- ✅ Respeta el rate limit con margen: ≥ 15 s entre envíos por defecto (`--delay 15`), también en modo interactivo.
- ✅ Solo envía campos y tipos admitidos por `SET_ACTIVITY` (sin campos desconocidos ni tipos 1/4/6; ver DECISIONS D-028).
- ✅ El informe JSON **no guarda tus datos**: del evento `READY` solo conserva `config` y los *nombres* de los campos de `user`.
- ❌ Nada de tokens, red, ni leer archivos, memoria o procesos de Discord.

> ⚠️ Mientras se ejecuta, **tus amigos pueden ver presencias de prueba** («Sonda PresenceForge», textos de relleno…) durante unos segundos cada una. Si prefieres que nadie las vea, ponte en *Invisible*, aunque entonces no podrás comprobarlas desde otra cuenta.

## Requisitos

1. Discord de escritorio abierto y con la sesión iniciada (Stable, PTB o Canary).
2. Una aplicación en <https://discord.com/developers/applications> → **New Application** (p. ej. «PresenceForge Test») → copia el **Application ID** de *General Information*.

## Uso

```powershell
# Batería completa: límites + casos visibles (≈ 18 min)
node tools/discord-probe/probe.mjs --client-id 123456789012345678

# Solo los casos visibles, con pausa para mirar tu perfil en cada uno
node tools/discord-probe/probe.mjs --client-id 123456789012345678 --suite features --interactive

# Fija una presencia completa 2 min (para verla desde otra cuenta: botones, URLs clicables)
node tools/discord-probe/probe.mjs --client-id 123456789012345678 --suite showcase --hold 120

# Autoprueba contra un servidor simulado (no toca Discord)
node tools/discord-probe/probe.mjs --self-test
```

El informe se guarda en `tools/discord-probe/results/probe-AAAAMMDD-HHMMSS.json`.

## Qué comprueba

| Suite | Casos | Qué averigua |
|---|---|---|
| `validation` | V01–V59 | Longitudes mín./máx. (`details`, `state`, `name`, textos de imagen, URLs, botones, party), si cuenta caracteres UTF-16, code points o bytes, si recorta espacios, unidades de `timestamps`, cómo se limpia la actividad (resultados en `docs/RESEARCH.md` §12) |
| `features` | F01–F15 | Visuales: `name` personalizado («Jugando a …»), `status_display_type` 0/1/2, URLs clicables, Escuchando/Viendo/Compitiendo con barra de progreso, GIF/WebP animados y AVIF por URL, cuenta atrás, truco de «hora local» |
| `ratelimit` | R01–R09 | **Opcional.** Ráfaga de 8 cambios en 8 s para ver si Discord responde con error, cierra el pipe o encola en silencio. No se ejecuta salvo que lo pidas |
