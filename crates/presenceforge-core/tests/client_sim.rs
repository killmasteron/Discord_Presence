//! Cliente de Discord contra el servidor simulado en memoria, con el **reloj pausado**
//! de `tokio`: los minutos de backoff pasan al instante y los tiempos son exactos.
//!
//! Salvo `a_stricter_configuration_is_honoured`, todas usan los valores de producción
//! del limitador (D-008) y del límite de handshakes (D-012).

#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use presenceforge_core::discord::{
    Activity, ActivityType, ApplicationId, BackoffConfig, ClientConfig, ClientState, ClientStatus,
    Desired, DiscordClient, FatalError, LimiterConfig, NoRuntime, Priority, TextLine,
    ValidatedActivity,
};
use serde_json::{Value, json};
use support::{
    Control, Event, HandshakeReply, MemoryConnector, MockDiscord, OTHER_ID, Reply, Slot, TEST_ID,
    frame_bytes,
};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

const S: Duration = Duration::from_secs(1);
const PID: u32 = 4242;

fn app(id: &str) -> ApplicationId {
    ApplicationId::parse(id).unwrap()
}

fn activity(details: &str) -> ValidatedActivity {
    Activity {
        kind: ActivityType::Playing,
        name: Some("PresenceForge".into()),
        // `details` exige al menos 2 caracteres (D-009).
        details: Some(TextLine::new(format!("Estado {details}"))),
        ..Activity::default()
    }
    .validate()
    .into_result()
    .unwrap()
}

fn json_of(activity: &ValidatedActivity) -> Value {
    serde_json::from_str(&activity.to_json().unwrap()).unwrap()
}

fn want(id: &str, activity: Option<&ValidatedActivity>, priority: Priority) -> Desired {
    Desired {
        client_id: Some(app(id)),
        activity: activity.cloned(),
        priority,
    }
}

fn show(activity: &ValidatedActivity) -> Desired {
    want(TEST_ID, Some(activity), Priority::Interactive)
}

fn config() -> ClientConfig {
    ClientConfig::default().with_pid(PID).with_seed(7)
}

fn start(mock: &MockDiscord) -> (DiscordClient, MemoryConnector) {
    let connector = MemoryConnector::new(mock);
    let client = DiscordClient::spawn(connector.clone(), config()).unwrap();
    (client, connector)
}

async fn wait_state(
    rx: &mut watch::Receiver<ClientStatus>,
    limit: Duration,
    what: &str,
    pred: impl FnMut(&ClientStatus) -> bool,
) -> ClientStatus {
    let status = timeout(limit, rx.wait_for(pred))
        .await
        .unwrap_or_else(|_| panic!("el estado no llegó a «{what}» en {limit:?}"))
        .expect("el actor sigue vivo");
    status.clone()
}

/// Invariantes que deben cumplirse en cualquier escenario: solo handshakes y
/// `SET_ACTIVITY` con nuestro `pid`, nonces únicos.
fn assert_clean(mock: &MockDiscord) {
    let mut nonces = Vec::new();
    for logged in mock.events() {
        match logged.event {
            Event::Other(op, body) => panic!(
                "frame no permitido: opcode {op}, {:?}",
                String::from_utf8_lossy(&body)
            ),
            Event::SetActivity { pid, nonce, .. } => {
                assert_eq!(pid, json!(PID));
                assert!(nonce.starts_with("pf-"), "{nonce}");
                assert!(!nonces.contains(&nonce), "nonce repetido: {nonce}");
                nonces.push(nonce);
            }
            Event::Handshake(h) => assert_eq!(h["v"], json!(1)),
            _ => {}
        }
    }
}

/// Envíos concedidos: nunca más de 3 en 20 s y al menos 5 s entre ellos.
fn assert_rate_respected(sets: &[(Instant, u64, Value)]) {
    for pair in sets.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= 5 * S, "envíos a menos de 5 s");
    }
    for i in 3..sets.len() {
        assert!(
            sets[i].0 - sets[i - 3].0 >= 20 * S,
            "más de 3 envíos en 20 s"
        );
    }
}

#[test]
fn spawning_outside_a_runtime_fails_cleanly() {
    let mock = MockDiscord::new();
    let err = DiscordClient::spawn(MemoryConnector::new(&mock), config()).unwrap_err();
    assert_eq!(err, NoRuntime);
}

#[tokio::test(start_paused = true)]
async fn connects_sends_and_reports_the_presence() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let mut status = client.status();
    let a = activity("Programando");
    client.set_desired(show(&a));

    mock.wait_sets(1, 10 * S).await;
    let st = wait_state(&mut status, 10 * S, "PresenceActive", |s| {
        s.state == ClientState::PresenceActive { pipe: 0 }
    })
    .await;
    assert!(st.user.is_some());
    assert_eq!(st.rejection, None);
    assert_eq!(st.confirmed.as_ref(), Some(&a));
    assert_eq!(
        mock.handshakes()[0].1,
        json!({"v": 1, "client_id": TEST_ID})
    );
    assert_eq!(mock.sets()[0].2, json_of(&a));
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn without_an_application_id_nothing_is_opened() {
    let mock = MockDiscord::new();
    let (client, connector) = start(&mock);
    let mut status = client.status();
    client.set_desired(Desired::default());
    sleep(120 * S).await;
    assert_eq!(connector.opens(), Vec::new());
    assert_eq!(client.status().borrow().state, ClientState::Idle);

    // Con ID conecta; al quitarlo limpia la presencia (con acuse) y se desconecta.
    let a = activity("A");
    client.set_desired(show(&a));
    mock.wait_sets(1, 10 * S).await;
    client.set_desired(Desired {
        priority: Priority::Interactive,
        ..Desired::default()
    });
    mock.wait_sets(2, 30 * S).await;
    assert_eq!(mock.sets()[1].2, Value::Null);
    wait_state(&mut status, 30 * S, "Idle", |s| {
        s.state == ClientState::Idle
    })
    .await;
    mock.wait_until(10 * S, "desconexión", |e| {
        e.iter().any(|l| l.event == Event::Disconnected)
    })
    .await;
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn rapid_edits_coalesce_into_the_latest_state() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("inicio")));
    mock.wait_sets(1, 10 * S).await;

    let mut last = None;
    for i in 0..20 {
        let a = activity(&format!("edición {i}"));
        client.set_desired(show(&a));
        last = Some(a);
        sleep(Duration::from_millis(100)).await;
    }
    sleep(60 * S).await;
    let sets = mock.sets();
    assert_eq!(sets.len(), 2, "20 ediciones deben dar un solo envío más");
    assert_eq!(sets[1].2, json_of(&last.unwrap()));
    assert!(sets[1].0 - sets[0].0 >= 5 * S);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn a_minute_of_edits_never_breaks_the_limits() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let mut last = None;
    for i in 0..120 {
        let a = activity(&format!("paso {i}"));
        client.set_desired(show(&a));
        last = Some(a);
        sleep(Duration::from_millis(500)).await;
    }
    sleep(60 * S).await;
    let sets = mock.sets();
    assert_rate_respected(&sets);
    assert_eq!(
        sets.last().unwrap().2,
        json_of(&last.unwrap()),
        "converge al último"
    );
    assert!(
        sets.len() <= 3 + 60 / 5,
        "demasiados envíos: {}",
        sets.len()
    );
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn background_changes_wait_fifteen_seconds() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(want(TEST_ID, Some(&activity("A")), Priority::Background));
    mock.wait_sets(1, 10 * S).await;
    sleep(S).await;
    client.set_desired(want(TEST_ID, Some(&activity("B")), Priority::Background));
    mock.wait_sets(2, 60 * S).await;
    let sets = mock.sets();
    assert!(sets[1].0 - sets[0].0 >= 15 * S);

    // Un cambio de fondo seguido de uno interactivo se trata como interactivo.
    client.set_desired(want(TEST_ID, Some(&activity("C")), Priority::Background));
    client.set_desired(want(TEST_ID, Some(&activity("D")), Priority::Background));
    let before = Instant::now();
    client.set_desired(want(TEST_ID, Some(&activity("E")), Priority::Interactive));
    client.set_desired(want(TEST_ID, Some(&activity("F")), Priority::Background));
    mock.wait_sets(3, 60 * S).await;
    let sets = mock.sets();
    assert_eq!(sets[2].2, json_of(&activity("F")));
    assert!(sets[2].0 - sets[1].0 < 15 * S);
    assert!(sets[2].0 >= before);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_state_is_not_sent_again() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let a = activity("A");
    client.set_desired(show(&a));
    mock.wait_sets(1, 10 * S).await;
    sleep(2 * S).await;
    client.set_desired(show(&a));
    sleep(60 * S).await;
    assert_eq!(mock.sets().len(), 1);

    // Ir a B y volver a A antes de que B salga: no se envía nada.
    client.set_desired(show(&activity("B")));
    client.set_desired(show(&a));
    sleep(60 * S).await;
    assert_eq!(mock.sets().len(), 1);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn rate_limit_errors_back_off_sixty_then_one_hundred_twenty_seconds() {
    let mock = MockDiscord::new();
    mock.push_reply(Reply::Error(5011, "You are being rate limited.".into()));
    mock.push_reply(Reply::Error(5011, "You are being rate limited.".into()));
    let (client, _) = start(&mock);
    let mut status = client.status();
    client.set_desired(show(&activity("A")));

    wait_state(&mut status, 10 * S, "RateLimited", |s| {
        matches!(s.state, ClientState::RateLimited { .. })
    })
    .await;
    mock.wait_sets(3, 400 * S).await;
    let sets = mock.sets();
    assert!(sets[1].0 - sets[0].0 >= 60 * S);
    assert!(sets[2].0 - sets[1].0 >= 120 * S);
    wait_state(&mut status, 10 * S, "PresenceActive", |s| {
        matches!(s.state, ClientState::PresenceActive { .. })
    })
    .await;
    // Mismo canal: no hubo reconexión por un error de frecuencia.
    assert_eq!(mock.handshakes().len(), 1);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn close_4002_waits_a_minute_before_reconnecting() {
    let mock = MockDiscord::new();
    mock.push_reply(Reply::Close(4002, "Rate limited".into()));
    let (client, _) = start(&mock);
    let mut status = client.status();
    let a = activity("A");
    client.set_desired(show(&a));
    wait_state(&mut status, 10 * S, "RateLimited", |s| {
        matches!(s.state, ClientState::RateLimited { .. })
    })
    .await;
    mock.wait_sets(2, 300 * S).await;
    let hs = mock.handshakes();
    assert_eq!(hs.len(), 2);
    assert!(hs[1].0 - hs[0].0 >= 60 * S);
    assert_eq!(mock.sets()[1].2, json_of(&a), "se reaplica tras reconectar");
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn rate_limit_during_the_handshake_also_backs_off() {
    for reply in [
        HandshakeReply::Close(4002, "Rate limited".into()),
        HandshakeReply::Error(5011, "rate limited".into()),
    ] {
        let mock = MockDiscord::new();
        mock.push_handshake(reply);
        let (client, _) = start(&mock);
        let mut status = client.status();
        client.set_desired(show(&activity("A")));
        wait_state(&mut status, 10 * S, "RateLimited", |s| {
            matches!(s.state, ClientState::RateLimited { .. })
        })
        .await;
        mock.wait_sets(1, 300 * S).await;
        let hs = mock.handshakes();
        assert!(hs[1].0 - hs[0].0 >= 60 * S);
        assert_clean(&mock);
    }
}

#[tokio::test(start_paused = true)]
async fn a_rejected_activity_is_reported_and_not_retried() {
    let mock = MockDiscord::new();
    let message = "child \"activity\" fails because [child \"details\" fails]";
    mock.push_reply(Reply::Error(4000, message.into()));
    let (client, _) = start(&mock);
    let mut status = client.status();
    client.set_desired(show(&activity("A")));

    let st = wait_state(&mut status, 10 * S, "rechazo", |s| s.rejection.is_some()).await;
    let rejection = st.rejection.unwrap();
    assert_eq!(rejection.code, 4000);
    assert_eq!(rejection.message, message);
    assert_eq!(st.state, ClientState::Connected { pipe: 0 });
    sleep(300 * S).await;
    assert_eq!(mock.sets().len(), 1, "no se reintenta lo rechazado");

    // Otra actividad sí se envía y, aceptada, borra el rechazo.
    client.set_desired(show(&activity("B")));
    wait_state(&mut status, 30 * S, "aceptada", |s| {
        s.rejection.is_none() && matches!(s.state, ClientState::PresenceActive { .. })
    })
    .await;
    assert_eq!(mock.sets().len(), 2);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_clear_closes_the_connection() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    mock.push_reply(Reply::Error(4000, "no".into()));
    client.set_desired(want(TEST_ID, None, Priority::Interactive));
    mock.wait_until(30 * S, "corte tras rechazar la limpieza", |e| {
        e.iter()
            .any(|l| l.conn == 1 && l.event == Event::Disconnected)
    })
    .await;
    assert_eq!(mock.sets()[1].2, Value::Null);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn switching_application_clears_first_and_reconnects() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let a = activity("A");
    client.set_desired(show(&a));
    mock.wait_sets(1, 10 * S).await;

    client.set_desired(want(OTHER_ID, Some(&a), Priority::Interactive));
    mock.wait_sets(3, 60 * S).await;
    let events = mock.events();
    let pos = |pred: &dyn Fn(&support::Logged) -> bool| events.iter().position(pred).unwrap();
    let clear = pos(&|l| {
        l.conn == 1 && matches!(&l.event, Event::SetActivity { activity, .. } if activity.is_null())
    });
    let second_hs = pos(&|l| {
        l.conn == 2 && matches!(&l.event, Event::Handshake(h) if h["client_id"] == json!(OTHER_ID))
    });
    let reapply = pos(&|l| l.conn == 2 && matches!(l.event, Event::SetActivity { .. }));
    assert!(clear < second_hs && second_hs < reapply);
    assert!(
        events
            .iter()
            .any(|l| l.conn == 1 && l.event == Event::Disconnected)
    );
    assert_eq!(mock.sets()[2].2, json_of(&a));
    assert_rate_respected(&mock.sets());
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn discord_closing_mid_session_reconnects_and_reapplies() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let mut status = client.status();
    let a = activity("A");
    client.set_desired(show(&a));
    mock.wait_sets(1, 10 * S).await;

    mock.control(&Control::Drop);
    wait_state(&mut status, 10 * S, "reconectando", |s| {
        matches!(s.state, ClientState::Connecting { .. })
    })
    .await;
    mock.wait_sets(2, 60 * S).await;
    let sets = mock.sets();
    assert_eq!(sets[1].1, 2, "en la conexión nueva");
    assert_eq!(sets[1].2, json_of(&a));
    // El limitador no se reinicia al reconectar.
    assert_rate_respected(&sets);

    // Un CLOSE corriente también reconecta.
    mock.control(&Control::Close(1000, "bye".into()));
    mock.wait_sets(3, 60 * S).await;
    assert_eq!(mock.sets()[2].1, 3);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_command_reconnects_after_ten_seconds() {
    let mock = MockDiscord::new();
    mock.push_reply(Reply::Silent);
    let (client, _) = start(&mock);
    let a = activity("A");
    client.set_desired(show(&a));
    mock.wait_sets(2, 120 * S).await;
    let sets = mock.sets();
    assert!(sets[1].0 - sets[0].0 >= 10 * S);
    assert_eq!(sets[1].1, 2);
    assert_eq!(sets[1].2, json_of(&a));
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn malformed_frames_force_a_clean_reconnect() {
    let mut oversized = Vec::new();
    oversized.extend_from_slice(&1_u32.to_le_bytes());
    oversized.extend_from_slice(&(1_u32 << 20).to_le_bytes());
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("demasiado grande", oversized),
        ("opcode desconocido", frame_bytes(99, b"{}")),
        ("handshake del servidor", frame_bytes(0, b"{}")),
    ];
    for (name, bytes) in cases {
        let mock = MockDiscord::new();
        mock.push_reply(Reply::Raw(bytes));
        let (client, _) = start(&mock);
        let a = activity("A");
        client.set_desired(show(&a));
        mock.wait_until(60 * S, name, |e| {
            e.iter()
                .any(|l| l.conn == 2 && matches!(l.event, Event::SetActivity { .. }))
        })
        .await;
        assert_clean(&mock);
    }
}

#[tokio::test(start_paused = true)]
async fn a_connection_cut_mid_frame_reconnects() {
    let mock = MockDiscord::new();
    mock.push_reply(Reply::Raw(
        frame_bytes(1, br#"{"cmd":"SET_ACTIVITY"}"#)[..12].to_vec(),
    ));
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    sleep(S).await;
    mock.control(&Control::Drop);
    mock.wait_sets(2, 60 * S).await;
    assert_eq!(mock.sets()[1].1, 2);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn unreadable_or_foreign_messages_are_ignored() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let mut status = client.status();
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    wait_state(&mut status, 10 * S, "activa", |s| {
        matches!(s.state, ClientState::PresenceActive { .. })
    })
    .await;

    mock.control(&Control::Raw(frame_bytes(1, b"esto no es JSON")));
    mock.control(&Control::Raw(frame_bytes(
        1,
        br#"{"cmd":"DISPATCH","evt":"ACTIVITY_JOIN","data":{}}"#,
    )));
    mock.control(&Control::Raw(frame_bytes(
        1,
        br#"{"cmd":"SET_ACTIVITY","data":null,"evt":null,"nonce":"ajeno"}"#,
    )));
    mock.control(&Control::Raw(frame_bytes(
        1,
        br#"{"cmd":"SET_ACTIVITY","evt":"ERROR","data":{"code":4000,"message":"ajeno"},"nonce":"ajeno"}"#,
    )));
    mock.control(&Control::Raw(frame_bytes(4, b"{}")));
    sleep(30 * S).await;
    assert_eq!(mock.handshakes().len(), 1, "sin reconexión");
    let st = client.status().borrow().clone();
    assert!(matches!(st.state, ClientState::PresenceActive { .. }));
    assert_eq!(st.rejection, None);

    client.set_desired(show(&activity("B")));
    mock.wait_sets(2, 30 * S).await;
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn pings_are_answered_with_the_same_body() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    mock.control(&Control::Ping(br#"{"n":7}"#.to_vec()));
    mock.wait_until(10 * S, "PONG", |e| {
        e.iter()
            .any(|l| l.event == Event::Pong(br#"{"n":7}"#.to_vec()))
    })
    .await;
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn shutdown_clears_and_waits_for_the_ack() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;

    let begun = Instant::now();
    client.shutdown(30 * S).await;
    let sets = mock.sets();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[1].2, Value::Null);
    assert!(
        sets[1].0 - sets[0].0 >= 5 * S,
        "la limpieza respeta el limitador"
    );
    assert!(Instant::now() - begun < 30 * S);
    mock.wait_until(5 * S, "desconexión", |e| {
        e.iter().any(|l| l.event == Event::Disconnected)
    })
    .await;
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn shutdown_without_time_closes_without_breaking_the_limiter() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    client.shutdown(S).await;
    mock.wait_until(5 * S, "desconexión", |e| {
        e.iter().any(|l| l.event == Event::Disconnected)
    })
    .await;
    assert_eq!(
        mock.sets().len(),
        1,
        "no se salta el espaciado para limpiar"
    );
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_client_closes_the_pipe() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    drop(client);
    mock.wait_until(5 * S, "desconexión", |e| {
        e.iter().any(|l| l.event == Event::Disconnected)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn handshakes_are_limited_to_two_per_minute() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    for n in 1..=5 {
        mock.wait_until(200 * S, "handshake", |e| {
            e.iter()
                .filter(|l| matches!(l.event, Event::Handshake(_)))
                .count()
                >= n
        })
        .await;
        sleep(Duration::from_millis(10)).await;
        mock.control(&Control::Drop);
    }
    let hs = mock.handshakes();
    for i in 2..hs.len() {
        assert!(
            hs[i].0 - hs[i - 2].0 >= 60 * S,
            "más de 2 handshakes en 60 s"
        );
    }
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn a_busy_or_silent_pipe_zero_falls_back_to_pipe_one() {
    for (slot, min_wait) in [(Slot::Busy, Duration::ZERO), (Slot::Silent, 5 * S)] {
        let mock = MockDiscord::new();
        let connector = MemoryConnector::new(&mock);
        connector.set_slot(0, slot);
        connector.set_slot(1, Slot::Mock);
        let began = Instant::now();
        let client = DiscordClient::spawn(connector.clone(), config()).unwrap();
        let mut status = client.status();
        client.set_desired(show(&activity("A")));
        wait_state(&mut status, 30 * S, "conectado al 1", |s| {
            s.state == ClientState::PresenceActive { pipe: 1 }
        })
        .await;
        assert!(Instant::now() - began >= min_wait);
        assert_clean(&mock);
    }
}

#[tokio::test(start_paused = true)]
async fn missing_discord_is_retried_with_growing_delays() {
    let mock = MockDiscord::new();
    let connector = MemoryConnector::new(&mock);
    connector.set_all(Slot::Missing);
    let client = DiscordClient::spawn(connector.clone(), config()).unwrap();
    let mut status = client.status();
    client.set_desired(show(&activity("A")));
    wait_state(&mut status, 5 * S, "DiscordNotFound", |s| {
        matches!(s.state, ClientState::DiscordNotFound { .. })
    })
    .await;
    sleep(120 * S).await;

    let attempts: Vec<Instant> = connector
        .opens()
        .into_iter()
        .filter(|(_, i)| *i == 0)
        .map(|(t, _)| t)
        .collect();
    let bases = [1, 2, 4, 8, 16, 30, 30];
    for (pair, base) in attempts.windows(2).zip(bases) {
        let gap = pair[1] - pair[0];
        let base = Duration::from_secs(base);
        assert!(
            gap <= base && gap >= base.mul_f64(0.8),
            "{gap:?} frente a {base:?}"
        );
    }
    assert!(attempts.len() >= 7);
    assert!(
        connector.opens().iter().all(|(_, i)| *i <= 9),
        "solo índices 0–9"
    );

    // Discord aparece: conecta en el siguiente intento.
    connector.set_slot(0, Slot::Mock);
    mock.wait_sets(1, 40 * S).await;
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn an_invalid_application_id_is_fatal_until_it_changes() {
    let cases = [
        (
            HandshakeReply::Close(4000, "Invalid Client ID".into()),
            FatalError::InvalidClientId,
        ),
        (
            HandshakeReply::Error(4007, "Invalid client id".into()),
            FatalError::InvalidClientId,
        ),
        (
            HandshakeReply::Close(4004, "Invalid version".into()),
            FatalError::UnsupportedVersion,
        ),
    ];
    for (reply, fatal) in cases {
        let mock = MockDiscord::new();
        mock.set_handshake_default(reply);
        let (client, _) = start(&mock);
        let mut status = client.status();
        client.set_desired(show(&activity("A")));
        wait_state(&mut status, 10 * S, "Error", |s| {
            s.state == ClientState::Error(fatal)
        })
        .await;
        sleep(600 * S).await;
        assert_eq!(mock.handshakes().len(), 1, "sin bucle de reintentos");

        // Otra edición con el mismo ID tampoco reintenta.
        client.set_desired(show(&activity("B")));
        sleep(60 * S).await;
        assert_eq!(mock.handshakes().len(), 1);

        // Con otro ID sí se vuelve a intentar.
        mock.set_handshake_default(HandshakeReply::Ready);
        client.set_desired(want(OTHER_ID, Some(&activity("B")), Priority::Interactive));
        mock.wait_sets(1, 60 * S).await;
        assert_eq!(mock.handshakes().len(), 2);
        assert_clean(&mock);
    }
}

#[tokio::test(start_paused = true)]
async fn a_closed_connection_during_the_session_can_be_fatal() {
    let mock = MockDiscord::new();
    let (client, _) = start(&mock);
    let mut status = client.status();
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    mock.control(&Control::Close(4000, "Invalid Client ID".into()));
    wait_state(&mut status, 10 * S, "Error", |s| {
        s.state == ClientState::Error(FatalError::InvalidClientId)
    })
    .await;
    sleep(300 * S).await;
    assert_eq!(mock.handshakes().len(), 1);
    assert_eq!(
        client.status().borrow().user,
        None,
        "sin conexión no hay usuario"
    );
    assert_eq!(client.status().borrow().confirmed, None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_handshake_tries_again_later() {
    let mock = MockDiscord::new();
    mock.push_handshake(HandshakeReply::Error(1000, "unknown".into()));
    mock.push_handshake(HandshakeReply::Silent);
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 120 * S).await;
    assert_eq!(mock.handshakes().len(), 3);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn pings_and_foreign_frames_during_the_handshake_are_handled() {
    let mock = MockDiscord::new();
    let mut before = frame_bytes(3, br#"{"h":1}"#);
    before.extend(frame_bytes(1, br#"{"cmd":"SET_ACTIVITY","nonce":"ajeno"}"#));
    before.extend(frame_bytes(1, br#"{"cmd":"DISPATCH","evt":"OTRO"}"#));
    before.extend(frame_bytes(1, b"esto no es JSON"));
    before.extend(frame_bytes(4, b"{}"));
    mock.push_handshake(HandshakeReply::Prefixed(
        before,
        Box::new(HandshakeReply::Ready),
    ));
    let (client, _) = start(&mock);
    client.set_desired(show(&activity("A")));
    mock.wait_sets(1, 10 * S).await;
    assert_eq!(mock.handshakes().len(), 1);
    assert!(
        mock.events()
            .iter()
            .any(|l| l.event == Event::Pong(br#"{"h":1}"#.to_vec()))
    );
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn an_ordinary_close_or_a_server_handshake_retries_later() {
    let mock = MockDiscord::new();
    mock.push_handshake(HandshakeReply::Close(1000, "adiós".into()));
    mock.push_handshake(HandshakeReply::Prefixed(
        frame_bytes(0, b"{}"),
        Box::new(HandshakeReply::Silent),
    ));
    let (client, _) = start(&mock);
    let mut status = client.status();
    client.set_desired(show(&activity("A")));
    wait_state(&mut status, 10 * S, "reintento", |s| {
        matches!(s.state, ClientState::Connecting { retry_in: Some(_) })
    })
    .await;
    mock.wait_sets(1, 120 * S).await;
    assert_eq!(mock.handshakes().len(), 3);
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn a_stricter_configuration_is_honoured() {
    let config = ClientConfig::default()
        .with_pid(PID)
        .with_seed(7)
        .with_limiter(LimiterConfig::default().with_min_spacing(15 * S))
        .with_handshake_limit(120 * S, 1)
        .with_reconnect(BackoffConfig {
            initial: 2 * S,
            max: 4 * S,
        })
        .with_timeouts(S, 2 * S);
    assert_eq!(config.pid(), PID);
    assert_eq!(config.limiter().min_spacing(), 15 * S);

    let mock = MockDiscord::new();
    mock.push_reply(Reply::Silent);
    let client = DiscordClient::spawn(MemoryConnector::new(&mock), config).unwrap();
    let handle = client.handle();
    handle.set_desired(show(&activity("A")));
    mock.wait_sets(2, 600 * S).await;

    let sets = mock.sets();
    let cut = mock
        .events()
        .into_iter()
        .find(|l| l.conn == 1 && l.event == Event::Disconnected)
        .unwrap();
    let waited = cut.at - sets[0].0;
    assert!(
        waited >= 2 * S && waited < 3 * S,
        "respuesta en 2 s: {waited:?}"
    );
    let hs = mock.handshakes();
    assert!(hs[1].0 - hs[0].0 >= 120 * S, "un handshake cada 120 s");

    let b = activity("B");
    handle.set_desired(show(&b));
    mock.wait_sets(3, 60 * S).await;
    let sets = mock.sets();
    assert!(sets[2].0 - sets[1].0 >= 15 * S);
    sleep(S).await;
    assert_eq!(handle.current_status().confirmed, Some(b));
    assert_clean(&mock);
}

#[tokio::test(start_paused = true)]
async fn a_relaxed_configuration_is_ignored() {
    let config = config().with_handshake_limit(S, 50);
    let mock = MockDiscord::new();
    let client = DiscordClient::spawn(MemoryConnector::new(&mock), config).unwrap();
    client.set_desired(show(&activity("A")));
    for n in 1..=4 {
        mock.wait_until(200 * S, "handshake", |e| {
            e.iter()
                .filter(|l| matches!(l.event, Event::Handshake(_)))
                .count()
                >= n
        })
        .await;
        sleep(Duration::from_millis(10)).await;
        mock.control(&Control::Drop);
    }
    let hs = mock.handshakes();
    assert!(
        hs[2].0 - hs[0].0 >= 60 * S,
        "el suelo de seguridad se mantiene"
    );
}
