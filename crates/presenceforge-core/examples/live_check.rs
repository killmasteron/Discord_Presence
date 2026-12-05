//! Comprobación manual contra el **Discord real** usando el cliente de PresenceForge.
//!
//! ```text
//! cargo run -p presenceforge-core --example live-check -- --client-id <ID> [--cierre-brusco]
//! ```
//!
//! Recorre: conectar → mostrar → actualizar → limpiar → mostrar → (el usuario cierra y
//! reabre Discord) → reaplicar → limpiar al salir. Con `--cierre-brusco`, al final cierra
//! el pipe **sin** limpiar para ver si Discord retira la presencia por sí solo
//! (`docs/RESEARCH.md` §14, pregunta 5).
//!
//! Seguridad: solo `SET_ACTIVITY` por el pipe oficial, con un espaciado de **15 s** entre
//! envíos (más estricto que el de la app) y como mucho 3 envíos por 20 s. No muestra
//! ningún dato de la cuenta de Discord.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use presenceforge_core::discord::{
    Activity, ActivityType, ApplicationId, ClientConfig, ClientState, ClientStatus, Desired,
    DiscordClient, LimiterConfig, NamedPipeConnector, Priority, TextLine, Timestamps,
    ValidatedActivity,
};
use tokio::sync::watch;
use tokio::time::timeout;

const USAGE: &str = "Uso: cargo run -p presenceforge-core --example live-check -- \
--client-id <ID> [--cierre-brusco]";

/// Espaciado entre envíos de esta comprobación.
const SPACING: Duration = Duration::from_secs(15);
/// Espera máxima a que Discord confirme un cambio.
const CONFIRM: Duration = Duration::from_secs(90);
/// Espera máxima a que el usuario cierre o reabra Discord.
const HUMAN: Duration = Duration::from_secs(600);

struct Args {
    client_id: ApplicationId,
    abrupt: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut client_id = None;
    let mut abrupt = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--client-id" => client_id = args.next(),
            "--cierre-brusco" => abrupt = true,
            "-h" | "--help" => return Err(USAGE.to_owned()),
            other => match other.strip_prefix("--client-id=") {
                Some(value) => client_id = Some(value.to_owned()),
                None => return Err(format!("Argumento desconocido: {other}\n{USAGE}")),
            },
        }
    }
    let raw = client_id.ok_or_else(|| USAGE.to_owned())?;
    let client_id =
        ApplicationId::parse(&raw).map_err(|e| format!("Application ID no válido: {e}"))?;
    Ok(Args { client_id, abrupt })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

fn activity(state: &str, start: u64) -> Result<ValidatedActivity, String> {
    Activity {
        kind: ActivityType::Playing,
        name: Some("Prueba PresenceForge".into()),
        details: Some(TextLine::new("Comprobación en vivo")),
        state: Some(TextLine::new(state)),
        timestamps: Some(Timestamps {
            start: Some(start),
            end: None,
        }),
        ..Activity::default()
    }
    .validate()
    .into_result()
    .map_err(|e| e.to_string())
}

fn describe(state: &ClientState) -> String {
    match state {
        ClientState::Idle => "inactivo".into(),
        ClientState::Connecting { retry_in: None } => "conectando…".into(),
        ClientState::Connecting { retry_in: Some(d) } => {
            format!("reintentando la conexión en {} s", d.as_secs())
        }
        ClientState::DiscordNotFound { retry_in } => format!(
            "no se encuentra Discord (¿está abierto?); reintento en {} s",
            retry_in.as_secs()
        ),
        ClientState::Connected { pipe } => format!("conectado (discord-ipc-{pipe}), sin presencia"),
        ClientState::PresenceActive { pipe } => {
            format!("conectado (discord-ipc-{pipe}), presencia activa")
        }
        ClientState::RateLimited { retry_in } => format!(
            "Discord pidió esperar (límite de frecuencia); {} s",
            retry_in.as_secs()
        ),
        ClientState::Error(e) => format!("error: {e}"),
    }
}

/// Muestra cada cambio de estado (nunca los datos del usuario).
fn print_states(mut rx: watch::Receiver<ClientStatus>) {
    tokio::spawn(async move {
        let mut last = None;
        loop {
            let (state, rejection) = {
                let status = rx.borrow_and_update();
                (status.state.clone(), status.rejection.clone())
            };
            if last.as_ref() != Some(&state) {
                println!("   · Estado: {}", describe(&state));
                last = Some(state);
            }
            if let Some(r) = rejection {
                println!(
                    "   · Discord rechazó la actividad ({}): {}",
                    r.code, r.message
                );
            }
            if rx.changed().await.is_err() {
                return;
            }
        }
    });
}

async fn read_line() -> String {
    tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line).map(|_| line)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or_default()
}

async fn ask(question: &str) -> Option<bool> {
    print!("\n>> {question} [s/n]: ");
    let _ = io::stdout().flush();
    match read_line().await.trim().to_lowercase().as_str() {
        "s" | "si" | "sí" | "y" | "yes" => Some(true),
        "n" | "no" => Some(false),
        _ => None,
    }
}

async fn pause(message: &str) {
    print!("\n>> {message} (pulsa Intro) ");
    let _ = io::stdout().flush();
    read_line().await;
}

async fn wait(
    rx: &mut watch::Receiver<ClientStatus>,
    limit: Duration,
    what: &str,
    pred: impl FnMut(&ClientStatus) -> bool,
) -> Result<(), String> {
    let reached = matches!(timeout(limit, rx.wait_for(pred)).await, Ok(Ok(_)));
    if reached {
        return Ok(());
    }
    Err(format!(
        "No se llegó a «{what}» en {} s (estado: {}).",
        limit.as_secs(),
        describe(&rx.borrow().state)
    ))
}

fn confirmed(expected: &ValidatedActivity) -> impl FnMut(&ClientStatus) -> bool + '_ {
    move |s| s.confirmed.as_ref() == Some(expected)
}

fn show(id: ApplicationId, activity: Option<&ValidatedActivity>) -> Desired {
    Desired {
        client_id: Some(id),
        activity: activity.cloned(),
        priority: Priority::Interactive,
    }
}

async fn run(args: Args, results: &mut Vec<(&'static str, Option<bool>)>) -> Result<(), String> {
    let config =
        ClientConfig::default().with_limiter(LimiterConfig::default().with_min_spacing(SPACING));
    let client =
        DiscordClient::spawn(NamedPipeConnector::discord(), config).map_err(|e| e.to_string())?;
    let mut status = client.status();
    print_states(client.status());
    let id = args.client_id;
    let start = now_ms();
    let first = activity("Paso 1: mostrar", start)?;
    let second = activity("Paso 2: actualizada", start)?;

    println!("\n[1/6] Conectando y mostrando la presencia…");
    client.set_desired(show(id, Some(&first)));
    wait(
        &mut status,
        CONFIRM,
        "presencia confirmada",
        confirmed(&first),
    )
    .await?;
    results.push((
        "Se muestra «Prueba PresenceForge» · «Paso 1: mostrar»",
        ask("¿Ves en tu perfil «Jugando a Prueba PresenceForge», «Comprobación en vivo», «Paso 1: mostrar» y el tiempo transcurrido?").await,
    ));

    println!("\n[2/6] Actualizando (el limitador espera hasta 15 s)…");
    client.set_desired(show(id, Some(&second)));
    wait(
        &mut status,
        CONFIRM,
        "actualización confirmada",
        confirmed(&second),
    )
    .await?;
    results.push((
        "Se actualiza a «Paso 2: actualizada»",
        ask("¿Ha cambiado la segunda línea a «Paso 2: actualizada» (sin reiniciar el tiempo)?")
            .await,
    ));

    println!("\n[3/6] Limpiando la presencia…");
    client.set_desired(show(id, None));
    wait(&mut status, CONFIRM, "presencia limpia", |s| {
        s.confirmed.is_none() && matches!(s.state, ClientState::Connected { .. })
    })
    .await?;
    results.push(("Se limpia", ask("¿Ha desaparecido la presencia?").await));

    println!("\n[4/6] Mostrándola de nuevo…");
    client.set_desired(show(id, Some(&first)));
    wait(
        &mut status,
        CONFIRM,
        "presencia confirmada",
        confirmed(&first),
    )
    .await?;

    println!(
        "\n[5/6] Ahora cierra Discord del todo (icono de la bandeja → «Salir de Discord»), \
         vuelve a abrirlo y espera: PresenceForge reconectará y reaplicará la presencia."
    );
    wait(&mut status, HUMAN, "Discord cerrado", |s| {
        !matches!(s.state, ClientState::PresenceActive { .. })
    })
    .await?;
    println!("   Cierre detectado. Esperando a que Discord vuelva…");
    wait(
        &mut status,
        HUMAN,
        "presencia reaplicada",
        confirmed(&first),
    )
    .await?;
    results.push((
        "Se reaplica tras cerrar y reabrir Discord",
        ask("¿Ha vuelto a aparecer la presencia «Paso 1: mostrar»?").await,
    ));

    finish(client, args.abrupt, results).await;
    Ok(())
}

/// Paso 6: salida ordenada (limpia con acuse) o cierre brusco del pipe (pregunta 5).
async fn finish(
    client: DiscordClient,
    abrupt: bool,
    results: &mut Vec<(&'static str, Option<bool>)>,
) {
    if !abrupt {
        println!("\n[6/6] Saliendo de forma ordenada (limpia y espera el acuse)…");
        client.shutdown(Duration::from_secs(30)).await;
        results.push((
            "Se limpia al salir",
            ask("¿Ha desaparecido la presencia?").await,
        ));
        return;
    }
    println!(
        "\n[6/6] Cierre brusco: se cierra el pipe SIN limpiar la presencia \
         (este proceso sigue vivo)."
    );
    drop(client);
    let answer = ask("Espera unos 15 s. ¿Ha desaparecido la presencia?").await;
    results.push((
        "Discord la retira al cerrarse el pipe (proceso vivo)",
        answer,
    ));
    if answer != Some(true) {
        pause(
            "Al pulsar Intro el proceso termina: comprueba entonces si la presencia \
             desaparece al morir el proceso y anótalo.",
        )
        .await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    println!("PresenceForge · comprobación en vivo contra Discord");
    println!("Solo se envía SET_ACTIVITY por el pipe local, con al menos 15 s entre envíos.");

    let mut results = Vec::new();
    let outcome = run(args, &mut results).await;
    if let Err(message) = &outcome {
        eprintln!("\n{message}");
    }

    println!("\nResumen:");
    for (check, answer) in &results {
        let mark = match answer {
            Some(true) => "sí",
            Some(false) => "NO",
            None => "sin respuesta",
        };
        println!("  - {check}: {mark}");
    }
    if outcome.is_ok() && results.iter().all(|(_, a)| *a == Some(true)) {
        println!("Todo correcto.");
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
