//! Honest real-time RTT probes (returns `None` when unreachable or unmeasured).

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::TcpStream;

/// Measures TCP connect RTT to `addr` with `timeout`. Returns `None` if unreachable.
pub async fn measure_tcp_rtt_ms(addr: SocketAddr, timeout: Duration) -> Option<u32> {
    let started = Instant::now();
    let res = tokio::time::timeout(timeout, TcpStream::connect(addr)).await;
    match res {
        Ok(Ok(_stream)) => u32::try_from(started.elapsed().as_millis()).ok(),
        _ => None,
    }
}

/// Measures an HTTP HEAD/GET round-trip time against `url`. Returns `None` if unreachable.
pub async fn measure_http_rtt_ms(url: &str, timeout: Duration) -> Option<u32> {
    let client = reqwest::Client::builder().timeout(timeout).build().ok()?;
    let started = Instant::now();
    let resp = client.get(url).send().await.ok()?;
    if resp.status().is_server_error() {
        return None;
    }
    u32::try_from(started.elapsed().as_millis()).ok()
}
