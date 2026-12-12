#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use mako_integrated_server::v774::{FlatBlocks, HostConfig, LocalServer, ServerConfig, TcpHost};
use mako_protocol::v774::{ConnectOptions, PlayEvent, connect};

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn the_day_runs_and_players_hear_about_it_every_second() {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let host = TcpHost::start(server, HostConfig::localhost(0)).unwrap();
    let addr = host.local_addr();
    let options = ConnectOptions::default();
    let configured = connect(
        &addr.ip().to_string(),
        addr.port(),
        "Clock",
        7,
        None,
        &options,
    )
    .unwrap();
    let mut play = configured.play().unwrap();
    let mut times = Vec::new();
    let deadline = Instant::now() + WAIT;
    while times.len() < 3 {
        assert!(Instant::now() < deadline, "timed out waiting for the time");
        if let PlayEvent::Time(time) = play.next_event(&options).unwrap() {
            assert!(time.tick_day_time, "the day clock runs");
            times.push((time.world_age, time.time_of_day));
        }
    }
    assert!(
        times.windows(2).all(|w| w[1].1 > w[0].1 && w[1].0 > w[0].0),
        "time moves forward: {times:?}"
    );
    let step = times[2].1 - times[1].1;
    assert!(
        (15..=25).contains(&step),
        "about one sync per second: {times:?}"
    );
}
