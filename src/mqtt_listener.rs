//! More MQTT listeners than the main one, see [MqttListenerConfig]

use crate::config::MqttListenerConfig;
use crate::interface;
use crate::interface::InterfaceError;
use crate::mqtt::Mqtt;
use crate::security::Authenticator;
use crate::security::Tls;
use anyhow::Context;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// How long to wait before trying to listen again: an address may take a moment
/// at boot, or come with a device plugged in days later
const RETRY: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(30);

/// A listener that is open, or that waits for its address
pub(crate) struct MqttListener {
    config: MqttListenerConfig,
    bound: Option<TcpListener>,
    tls: Option<Tls>,
}

impl MqttListener {
    /// Opens the listener. Mistakes in its settings are errors even if it has to wait
    /// for its address.
    pub async fn open(config: &MqttListenerConfig) -> anyhow::Result<Self> {
        let name = &config.name;
        let tls = config
            .tls
            .as_ref()
            .map(Tls::load)
            .transpose()
            .with_context(|| format!("Invalid TLS configuration for {name}"))?;
        let bound = match address(config) {
            Ok(address) => match TcpListener::bind(address).await {
                Ok(listener) => Some(listener),
                // Why is logged by the first of the next attempts
                Err(_) if config.wait => None,
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("Failed to listen for {name} on {address}"))
                }
            },
            Err(err) if config.wait => {
                warn!(
                    "Not listening for {name} yet, until the network interface {} has an address: {err}",
                    config.interface.as_deref().unwrap_or_default()
                );
                None
            }
            Err(err) => anyhow::bail!("Failed to listen for {name}: {err}"),
        };
        Ok(MqttListener {
            config: config.clone(),
            bound,
            tls,
        })
    }

    pub fn config(&self) -> &MqttListenerConfig {
        &self.config
    }

    /// Serves its clients, once it is open
    pub async fn serve(self, mqtt: Arc<Mqtt>, auth: Authenticator, shutdown: CancellationToken) {
        let listener = match self.bound {
            Some(listener) => listener,
            None => tokio::select! {
                listener = bind_later(&self.config) => listener,
                _ = shutdown.cancelled() => return,
            },
        };
        mqtt.serve_extra(listener, self.tls, auth, shutdown).await
    }
}

/// The address to listen on, or why there is none now
fn address(config: &MqttListenerConfig) -> Result<SocketAddr, InterfaceError> {
    match &config.interface {
        Some(interface) => interface::listen_address(interface, config.address, config.port),
        None => Ok(SocketAddr::new(
            config.address.unwrap_or(Ipv4Addr::UNSPECIFIED.into()),
            config.port,
        )),
    }
}

async fn bind_later(config: &MqttListenerConfig) -> TcpListener {
    let mut wait = *RETRY.start();
    let mut failure = String::new();
    loop {
        if let Ok(address) = address(config) {
            match TcpListener::bind(address).await {
                Ok(listener) => return listener,
                Err(err) => {
                    let err = format!("Failed to listen for {} on {address}: {err}", config.name);
                    if err != failure {
                        warn!("{err}");
                        failure = err;
                    }
                }
            }
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(*RETRY.end());
    }
}
