//! Cliente real contra el Discord simulado sobre **pipes con nombre reales** de Windows,
//! con un prefijo privado por prueba (`\\.\pipe\presenceforge-test-…`): nunca se toca el
//! Discord del equipo.
//!
//! Van en tiempo real (el reloj pausado de `tokio` no es compatible con E/S real) y con
//! los valores de producción del limitador, así que el ciclo completo tarda ~25 s. La
//! lógica temporal fina se prueba con reloj pausado en `client_sim.rs`.

#![cfg(windows)]
#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use presenceforge_core::discord::{
    Activity, ActivityType, ApplicationId, ClientConfig, ClientState, ClientStatus, Desired,
    DiscordClient, FatalError, NamedPipeConnector, Priority, TextLine, Timestamps,
    ValidatedActivity,
};
use serde_json::{Value, json};
use support::{
    Control, Event, HandshakeReply, MockDiscord, TEST_ID, busy_pipe, spawn_pipe, unique_prefix,
};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

const S: Duration = Duration::from_secs(1);

fn activity(details: &str, state: &str) -> ValidatedActivity {
    Activity {
        kind: ActivityType::Playing,
        name: Some("PresenceForge".into()),
        details: Some(TextLine::new(details)),
        state: Some(TextLine::new(state)),
        timestamps: Some(Timestamps {
            start: Some(1_796_469_777_000),
            end: None,
        }),
        ..Activity::default()
    }
    .validate()
    .into_result()
    .unwrap()
}

fn json_of(activity: &ValidatedActivity) -> Value {
    serde_json::from_str(&activity.to_json().unwrap()).unwrap()
}

fn show(activity: Option<&ValidatedActivity>) -> Desired {
    Desired {
        client_id: Some(ApplicationId::parse(TEST_ID).unwrap()),
        activity: activity.cloned(),
        priority: Priority::Interactive,
    }
}

fn client(prefix: &str) -> DiscordClient {
    let config = ClientConfig::default().with_pid(4242);
    DiscordClient::spawn(NamedPipeConnector::with_prefix(prefix), config).unwrap()
}

async fn wait_state(
    rx: &mut watch::Receiver<ClientStatus>,
    limit: Duration,
    what: &str,
    pred: impl FnMut(&ClientStatus) -> bool,
) {
    timeout(limit, rx.wait_for(pred))
        .await
        .unwrap_or_else(|_| panic!("el estado no llegó a «{what}» en {limit:?}"))
        .expect("el actor sigue vivo");
}

fn only_allowed_frames(mock: &MockDiscord) {
    assert!(
        !mock
            .events()
            .iter()
            .any(|l| matches!(l.event, Event::Other(..))),
        "solo handshake y SET_ACTIVITY"
    );
}

/// Conectar → set → actualizar → clear → set → «Discord se cierra» → reconexión →
/// reaplicación, con los límites de producción.
#[tokio::test]
async fn full_lifecycle_with_restart_and_reapply() {
    let prefix = unique_prefix();
    let path = format!("{prefix}0");
    let mock = MockDiscord::new();
    let server = spawn_pipe(&path, &mock);
    let client = client(&prefix);
    let mut status = client.status();

    let a = activity("Programando con IA", "Construyendo algo grande");
    let b = activity("Revisando cambios", "Casi listo");

    client.set_desired(show(Some(&a)));
    mock.wait_sets(1, 10 * S).await;
    wait_state(&mut status, 5 * S, "PresenceActive", |s| {
        s.state == ClientState::PresenceActive { pipe: 0 }
    })
    .await;

    client.set_desired(show(Some(&b)));
    mock.wait_sets(2, 15 * S).await;
    client.set_desired(show(None));
    mock.wait_sets(3, 15 * S).await;
    wait_state(&mut status, 5 * S, "Connected", |s| {
        s.state == ClientState::Connected { pipe: 0 }
    })
    .await;
    client.set_desired(show(Some(&a)));
    mock.wait_sets(4, 30 * S).await;

    let sets = mock.sets();
    assert_eq!(sets[0].2, json_of(&a));
    assert_eq!(sets[1].2, json_of(&b));
    assert_eq!(sets[2].2, Value::Null);
    assert_eq!(sets[3].2, json_of(&a));
    for pair in sets.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= 5 * S);
    }
    assert!(sets[3].0 - sets[0].0 >= 20 * S, "máximo 3 envíos en 20 s");

    // Discord se cierra: desaparece el pipe y se cortan las conexiones.
    server.abort();
    mock.control(&Control::Drop);
    wait_state(&mut status, 5 * S, "reconectando", |s| {
        matches!(
            s.state,
            ClientState::Connecting { .. } | ClientState::DiscordNotFound { .. }
        )
    })
    .await;
    assert_eq!(status.borrow().user, None);
    timeout(5 * S, async {
        while mock.live_connections() > 0 {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    sleep(Duration::from_millis(300)).await;

    // Discord vuelve: reconexión y reaplicación de lo deseado.
    let _server = spawn_pipe(&path, &mock);
    mock.wait_sets(5, 40 * S).await;
    let sets = mock.sets();
    assert_eq!(sets[4].1, 2, "en la conexión nueva");
    assert_eq!(sets[4].2, json_of(&a));
    assert!(
        sets[4].0 - sets[3].0 >= 5 * S,
        "el limitador no se reinicia"
    );
    assert_eq!(mock.handshakes().len(), 2);
    wait_state(&mut status, 5 * S, "PresenceActive", |s| {
        s.state == ClientState::PresenceActive { pipe: 0 }
    })
    .await;
    only_allowed_frames(&mock);
}

#[tokio::test]
async fn busy_index_zero_falls_back_to_index_one() {
    let prefix = unique_prefix();
    let _busy = busy_pipe(&format!("{prefix}0")).await;
    let mock = MockDiscord::new();
    let _server = spawn_pipe(&format!("{prefix}1"), &mock);
    let client = client(&prefix);
    let mut status = client.status();
    client.set_desired(show(Some(&activity("Viendo una serie", "Temporada 2"))));
    wait_state(&mut status, 10 * S, "PresenceActive en el 1", |s| {
        s.state == ClientState::PresenceActive { pipe: 1 }
    })
    .await;
    assert_eq!(mock.sets().len(), 1);
    only_allowed_frames(&mock);
}

#[tokio::test]
async fn invalid_client_id_stops_without_a_retry_loop() {
    let prefix = unique_prefix();
    let mock = MockDiscord::new();
    mock.set_handshake_default(HandshakeReply::Close(4000, "Invalid Client ID".into()));
    let _server = spawn_pipe(&format!("{prefix}0"), &mock);
    let client = client(&prefix);
    let mut status = client.status();
    client.set_desired(show(Some(&activity("Estudiando", "Matemáticas"))));
    wait_state(&mut status, 10 * S, "Error", |s| {
        s.state == ClientState::Error(FatalError::InvalidClientId)
    })
    .await;
    sleep(3 * S).await;
    assert_eq!(mock.handshakes().len(), 1, "sin bucle de reintentos");
    assert_eq!(mock.sets(), Vec::new());
}

#[tokio::test]
async fn discord_not_running_then_started() {
    let prefix = unique_prefix();
    let mock = MockDiscord::new();
    let client = client(&prefix);
    let mut status = client.status();
    client.set_desired(show(Some(&activity("Escuchando música", "Lo-fi"))));
    wait_state(&mut status, 5 * S, "DiscordNotFound", |s| {
        matches!(s.state, ClientState::DiscordNotFound { .. })
    })
    .await;
    sleep(Duration::from_millis(1500)).await;
    let _server = spawn_pipe(&format!("{prefix}0"), &mock);
    mock.wait_sets(1, 10 * S).await;
    only_allowed_frames(&mock);
}

#[tokio::test]
async fn ping_is_answered_over_a_real_pipe() {
    let prefix = unique_prefix();
    let mock = MockDiscord::new();
    let _server = spawn_pipe(&format!("{prefix}0"), &mock);
    let client = client(&prefix);
    client.set_desired(show(Some(&activity("En una reunión", "Equipo"))));
    mock.wait_sets(1, 10 * S).await;
    mock.control(&Control::Ping(br#"{"t":1}"#.to_vec()));
    mock.wait_until(5 * S, "PONG", |e| {
        e.iter()
            .any(|l| l.event == Event::Pong(br#"{"t":1}"#.to_vec()))
    })
    .await;
    assert_eq!(
        mock.handshakes()[0].1,
        json!({"v": 1, "client_id": TEST_ID})
    );

    // Apagado ordenado por el pipe real: limpia y espera el acuse.
    client.shutdown(15 * S).await;
    assert_eq!(mock.sets().last().unwrap().2, Value::Null);
    only_allowed_frames(&mock);
}
