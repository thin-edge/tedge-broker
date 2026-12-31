//! The broker as a program of its own

use anyhow::Context;
use camino::Utf8PathBuf;
use clap::Parser;
use std::io::IsTerminal;
use std::net::SocketAddr;
use tedge_broker::Config;
use tracing::debug;
use tracing::info;
use tracing::warn;
use tracing_subscriber::EnvFilter;

/// Knows how much memory is in use, for [write_heap_stats]
#[global_allocator]
static ALLOCATOR: cap::Cap<std::alloc::System> = cap::Cap::new(std::alloc::System, usize::MAX);

/// Names a file to which the size of the heap in use (bytes) is written every 10 s,
/// for long-running tests (tests/bench/cmd/soak) that must tell a leak from memory
/// that the allocator keeps after it was freed
const HEAP_STATS_FILE: &str = "TEDGE_HEAP_STATS_FILE";

/// The exit status when a port the broker needs is in use, for service managers: a
/// restart does not help (systemd's `RestartPreventExitStatus=255`)
const EXIT_PORT_IN_USE: i32 = 255;

/// MQTT and NATS message broker with JetStream for small devices
#[derive(Debug, Parser)]
#[clap(name = "tedge-broker", version)]
struct Options {
    /// Configuration file, in the format of nats-server. Without one, clients on this
    /// device are served on 127.0.0.1, with NATS on port 4222 and MQTT on 1883, and --state-dir is needed
    #[clap(short, long)]
    config: Option<Utf8PathBuf>,

    /// Address, or port on 127.0.0.1, for NATS clients, over that of the configuration file
    #[clap(long, visible_alias = "nats", value_name = "ADDR", value_parser = parse_listen)]
    listen: Option<SocketAddr>,

    /// Address, or port on 127.0.0.1, for MQTT clients, over that of the configuration file
    #[clap(long, value_name = "ADDR", value_parser = parse_listen)]
    mqtt: Option<SocketAddr>,

    /// Directory for streams, MQTT sessions and retained messages, over that of the
    /// configuration file
    #[clap(long, value_name = "DIR")]
    state_dir: Option<Utf8PathBuf>,

    /// Started as root, switch to this user before anything is opened
    #[cfg(unix)]
    #[clap(long)]
    user: Option<String>,

    /// The group to switch to with --user, by default the one with the name of the user
    #[cfg(unix)]
    #[clap(long, requires = "user")]
    group: Option<String>,

    /// Log level: error, warn, info, debug or trace, or a filter as in RUST_LOG
    #[clap(long, value_name = "LEVEL")]
    log_level: Option<String>,
}

/// An address to listen on, or a port on 127.0.0.1
fn parse_listen(value: &str) -> Result<SocketAddr, String> {
    if let Ok(port) = value.parse::<u16>() {
        return Ok(SocketAddr::from(([127, 0, 0, 1], port)));
    }
    value
        .parse()
        .map_err(|_| format!("{value:?} is neither an address such as 127.0.0.1:1883 nor a port"))
}

fn main() -> anyhow::Result<()> {
    write_heap_stats();
    let options = Options::parse();
    init_log(options.log_level.as_deref())?;
    let runtime = tokio::runtime::Runtime::new().context("Failed to start the runtime")?;
    // On the heap, as the main thread keeps the pages of its stack
    match runtime.block_on(Box::pin(run(options))) {
        Err(err) if tedge_broker::is_port_in_use(&err) => {
            eprintln!("Error: {err:?}");
            std::process::exit(EXIT_PORT_IN_USE)
        }
        result => result,
    }
}

fn init_log(level: Option<&str>) -> anyhow::Result<()> {
    let filter = match level {
        Some(level) => EnvFilter::try_new(level).context("--log-level")?,
        None => EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .init();
    Ok(())
}

async fn run(options: Options) -> anyhow::Result<()> {
    let config = configuration(&options).await?;
    #[cfg(unix)]
    if let Some(user) = &options.user {
        switch_user(user, options.group.as_deref().unwrap_or(user), &config)?;
    }
    let mut signals = Signals::listen()?;
    let broker = tedge_broker::start(config).await?;
    // Started: from now on, only the code that the broker runs is mapped again
    if let Ok(Some((before, after))) =
        tokio::task::spawn_blocking(tedge_broker::release_startup_pages).await
    {
        debug!("Released the pages that starting used: {before} KiB mapped, {after} KiB now");
    }
    tokio::select! {
        _ = signals.stop() => broker.stop().await,
        err = broker.failed() => {
            // Saves what it still can
            let _ = broker.stop().await;
            Err(err)
        }
    }
}

async fn configuration(options: &Options) -> anyhow::Result<Config> {
    let mut config = match &options.config {
        Some(file) => Config::from_file(file).await?,
        None => Config::local(
            SocketAddr::from(([127, 0, 0, 1], 4222)),
            SocketAddr::from(([127, 0, 0, 1], 1883)),
            options.state_dir.clone().context(
                "Give a configuration file with --config, or a directory with --state-dir",
            )?,
        ),
    };
    if let Some(address) = options.listen {
        config.broker.listen = address;
    }
    if let Some(address) = options.mqtt {
        config
            .broker
            .mqtt
            .as_mut()
            .context("--mqtt: the configuration file has no mqtt block, so MQTT is off")?
            .listen = address;
    }
    if let Some(dir) = &options.state_dir {
        config
            .broker
            .jetstream
            .as_mut()
            .context(
                "--state-dir: the configuration file has no jetstream block, so nothing is stored",
            )?
            .store_dir = dir.clone();
    }
    if let Some(js) = config.broker.jetstream.as_mut() {
        // Of a systemd unit with RuntimeDirectory=
        js.runtime_dir = js.runtime_dir.take().or_else(|| {
            let dirs = std::env::var("RUNTIME_DIRECTORY").ok()?;
            Some(dirs.split(':').next()?.into()).filter(|dir: &Utf8PathBuf| dir.is_absolute())
        });
    }
    Ok(config)
}

#[cfg(unix)]
fn switch_user(user: &str, group: &str, config: &Config) -> anyhow::Result<()> {
    let js = config.broker.jetstream.as_ref();
    let not_given = tedge_broker::privileges::switch_to_user(
        user,
        group,
        js.and_then(|js| js.runtime_dir.as_deref()),
        js.map(|js| js.store_dir.as_path()),
    )?;
    let Some(not_given) = not_given else {
        return Ok(());
    };
    info!("Running as the user {user} and group {group}");
    for (dir, err) in not_given {
        warn!(
            "Cannot give {dir} to the user {user}, so messages stored there may be missing: {err}"
        );
    }
    Ok(())
}

/// SIGTERM, SIGINT and SIGQUIT stop the broker, which then saves its state. SIGHUP does
/// nothing, rather than to kill it with its state unsaved
struct Signals {
    #[cfg(unix)]
    signals: [tokio::signal::unix::Signal; 4],
}

impl Signals {
    #[cfg(unix)]
    fn listen() -> anyhow::Result<Self> {
        use tokio::signal::unix::signal;
        use tokio::signal::unix::SignalKind;
        let listen = |kind| signal(kind).context("Failed to listen for signals");
        Ok(Signals {
            signals: [
                listen(SignalKind::terminate())?,
                listen(SignalKind::interrupt())?,
                listen(SignalKind::quit())?,
                listen(SignalKind::hangup())?,
            ],
        })
    }

    #[cfg(not(unix))]
    fn listen() -> anyhow::Result<Self> {
        Ok(Signals {})
    }

    #[cfg(unix)]
    async fn stop(&mut self) {
        let [term, int, quit, hangup] = &mut self.signals;
        loop {
            tokio::select! {
                _ = term.recv() => return,
                _ = int.recv() => return,
                _ = quit.recv() => return,
                _ = hangup.recv() => warn!("SIGHUP: the configuration is not reloaded; restart instead"),
            }
        }
    }

    #[cfg(not(unix))]
    async fn stop(&mut self) {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn write_heap_stats() {
    let Some(path) = std::env::var_os(HEAP_STATS_FILE) else {
        return;
    };
    std::thread::spawn(move || loop {
        let _ = std::fs::write(&path, ALLOCATOR.allocated().to_string());
        std::thread::sleep(std::time::Duration::from_secs(10));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listen_address_can_be_a_port_on_the_loopback_interface() {
        for (value, expected) in [
            ("30100", "127.0.0.1:30100"),
            ("0.0.0.0:1883", "0.0.0.0:1883"),
            ("[::1]:1883", "[::1]:1883"),
        ] {
            assert_eq!(parse_listen(value), Ok(expected.parse().unwrap()));
        }
        assert!(parse_listen("localhost:1883").is_err());
    }

    #[tokio::test]
    async fn the_command_line_is_over_the_configuration_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("broker.conf");
        std::fs::write(
            &file,
            "listen: 127.0.0.1:1\njetstream { store_dir: /nonexistent }\nmqtt { port: 2 }\n",
        )
        .unwrap();
        let file = file.to_str().unwrap();
        let args = ["tedge-broker", "-c", file, "--nats", "31", "--mqtt", "32"];
        let args = args.into_iter().chain(["--state-dir", "/state"]);

        let config = configuration(&Options::parse_from(args)).await.unwrap();

        assert_eq!(config.broker.listen.port(), 31);
        assert_eq!(config.broker.mqtt.unwrap().listen.port(), 32);
        assert_eq!(config.broker.jetstream.unwrap().store_dir, "/state");
    }

    #[tokio::test]
    async fn options_without_an_effect_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("broker.conf");
        std::fs::write(&file, "listen: 127.0.0.1:1\n").unwrap();
        let file = file.to_str().unwrap();
        for option in [["--mqtt", "32"], ["--state-dir", "/state"]] {
            let args = ["tedge-broker", "-c", file].into_iter().chain(option);
            let err = configuration(&Options::parse_from(args)).await.unwrap_err();
            assert!(err.to_string().contains(option[0]), "{err}");
        }
        let nothing = Options::parse_from(["tedge-broker"]);
        assert!(configuration(&nothing).await.is_err());
    }
}
