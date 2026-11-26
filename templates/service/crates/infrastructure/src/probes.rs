//! Readiness probes. The composition wraps them in closures and hands the closures to the
//! transport, so the api crate never imports a driver.

use std::time::Duration;

use sqlx::postgres::PgPool;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// A probe that waits forever turns a dead dependency into a dead health check, which the
/// load balancer reads as "the process is wedged".
const PROBE_BUDGET: Duration = Duration::from_millis(750);

pub async fn database(pool: &PgPool) -> bool {
    timeout(PROBE_BUDGET, sqlx::query("SELECT 1").execute(pool))
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false)
}

/// Opening a multiplexed connection proves reachability and credentials in one round trip;
/// no command is needed and no key is ever sent through this route.
pub async fn redis(url: &str) -> bool {
    let probe = async {
        match redis::Client::open(url) {
            Ok(client) => client.get_multiplexed_async_connection().await.is_ok(),
            Err(_) => false,
        }
    };
    timeout(PROBE_BUDGET, probe).await.unwrap_or(false)
}

/// The broker is probed at the TCP layer: a handshake answers "is RabbitMQ listening"
/// without a login, and the relay reports an authentication failure on its own.
pub async fn broker(url: &str) -> bool {
    let Some(authority) = authority(url) else {
        return false;
    };
    timeout(PROBE_BUDGET, TcpStream::connect(authority))
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false)
}

/// `amqp://user:pass@host:5672/vhost` to `host:5672`. No URL crate: this is the only
/// parsing the template needs and a dependency has to earn its place.
fn authority(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let rest = rest.rsplit('@').next()?;
    let host = rest.split(['/', '?']).next()?;
    if host.is_empty() {
        return None;
    }
    Some(if host.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:5672")
    })
}

#[cfg(test)]
mod tests {
    use super::authority;

    #[test]
    fn credentials_never_reach_the_probe() {
        assert_eq!(
            authority("amqp://app:secret@rabbit:5672/").as_deref(),
            Some("rabbit:5672")
        );
    }

    #[test]
    fn a_missing_port_becomes_the_amqp_default() {
        assert_eq!(
            authority("amqp://localhost/").as_deref(),
            Some("localhost:5672")
        );
        assert_eq!(authority("not-a-url"), None);
    }
}
