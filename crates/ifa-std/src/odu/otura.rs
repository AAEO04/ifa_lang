//! # Òtúrá Domain (1011)
//!
//! The Messenger - Networking
//!
//! Tokio async networking with rustls for TLS and SSRF protection.
//! Uses a shared `reqwest::Client` for connection pooling and a persistent
//! tokio runtime (owned by `StdRegistry`) to avoid per-call runtime creation.

use crate::esu::Esu;
use crate::impl_odu_domain;
use ifa_vm::error::{IfaError, IfaResult};
use std::net::IpAddr;
#[cfg(feature = "network")]
use tokio::net::{TcpListener, TcpStream};

/// Blocked hosts for SSRF protection
const BLOCKED_HOSTS: &[&str] = &[
    "localhost",
    "127.0.0.1",
    "0.0.0.0",
    "::1",
    "metadata.google.internal",
    "169.254.169.254", // AWS/Cloud metadata
];

use crate::sandbox_shim::Ofun;

/// Òtúrá - The Messenger (Networking)
pub struct Otura {
    esu: Esu,
    /// Shared HTTP client with connection pooling and keep-alive.
    /// Reused across all requests — no per-call client creation.
    #[cfg(feature = "network")]
    client: reqwest::Client,
}

impl Default for Otura {
    fn default() -> Self {
        Self {
            esu: Esu::default(),
            #[cfg(feature = "network")]
            client: reqwest::Client::builder()
                .user_agent("IfaLang/1.3")
                .build()
                .expect("reqwest::Client::build failed"),
        }
    }
}

impl_odu_domain!(Otura, "Òtúrá", "1011", "The Messenger - Networking");

impl Otura {
    pub fn new(esu: Esu) -> Self {
        Self {
            esu,
            #[cfg(feature = "network")]
            client: reqwest::Client::builder()
                .user_agent("IfaLang/1.3")
                .build()
                .expect("reqwest::Client::build failed"),
        }
    }

    /// Check if host is allowed (SSRF protection + Capability)
    pub fn ṣàyẹ̀wò(&self, host: &str) -> bool {
        if self
            .esu
            .enforce_crossroads(
                &Ofun::Network {
                    domains: vec![host.to_string()],
                },
                &format!("Òtúrá::ṣàyẹ̀wò({})", host),
            )
            .is_err()
        {
            return false;
        }

        let host_lower = host.to_lowercase();

        // Block known dangerous hosts
        for blocked in BLOCKED_HOSTS {
            if host_lower == *blocked || host_lower.ends_with(blocked) {
                return false;
            }
        }

        // Block private/reserved IP ranges
        if let Ok(ip) = host.parse::<IpAddr>()
            && is_blocked_ip(ip)
        {
            return false;
        }

        true
    }
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || is_cgnat
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

#[cfg(feature = "network")]
impl Otura {
    async fn check_url_ssrf(&self, url: &str) -> IfaResult<()> {
        let authority = url
            .split("://")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .ok_or_else(|| IfaError::Runtime("Invalid URL".into()))?;
        let host = authority.split(':').next().unwrap_or(authority);
        if !self.ṣàyẹ̀wò(host) {
            return Err(IfaError::SsrfBlocked(host.to_string()));
        }
        if host.parse::<IpAddr>().is_err() {
            let port: u16 = authority
                .split(':')
                .nth(1)
                .and_then(|p| p.parse().ok())
                .unwrap_or(if url.starts_with("https://") { 443 } else { 80 });
            let addrs = tokio::net::lookup_host((host, port))
                .await
                .map_err(|e| IfaError::ConnectionFailed(format!("DNS resolution failed: {e}")))?;
            for addr in addrs {
                if is_blocked_ip(addr.ip()) {
                    return Err(IfaError::SsrfBlocked(format!(
                        "{host} resolved to blocked IP {}",
                        addr.ip()
                    )));
                }
            }
        }
        Ok(())
    }

    /// HTTP GET request (gbà)
    /// Uses the shared `reqwest::Client` for connection pooling and keep-alive.
    pub async fn gba(&self, url: &str) -> IfaResult<String> {
        self.check_url_ssrf(url).await?;

        self.client
            .get(url)
            .send()
            .await
            .map_err(|e| IfaError::ConnectionFailed(e.to_string()))?
            .text()
            .await
            .map_err(|e| IfaError::Custom(format!("Response error: {}", e)))
    }

    /// HTTP POST request (rán)
    /// Uses the shared `reqwest::Client` for connection pooling and keep-alive.
    pub async fn ran(&self, url: &str, body: &str) -> IfaResult<String> {
        self.check_url_ssrf(url).await?;

        self.client
            .post(url)
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| IfaError::ConnectionFailed(e.to_string()))?
            .text()
            .await
            .map_err(|e| IfaError::Custom(format!("Response error: {}", e)))
    }

    /// Full HTTP request (ìbéèrè): supports method, headers, body, and returns status/headers/body.
    pub async fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> IfaResult<(u16, std::collections::HashMap<String, String>, String)> {
        self.check_url_ssrf(url).await?;

        let parsed_method = reqwest::Method::from_bytes(method.trim().to_ascii_uppercase().as_bytes())
            .map_err(|_| IfaError::ArgumentError(format!("Invalid HTTP method: '{method}'")))?;

        let mut req = self.client.request(parsed_method, url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        if let Some(b) = body {
            req = req.body(b.to_string());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| IfaError::ConnectionFailed(e.to_string()))?;
        let status = resp.status().as_u16();
        let mut resp_headers = std::collections::HashMap::new();
        for (k, v) in resp.headers() {
            if let Ok(val_str) = v.to_str() {
                resp_headers.insert(k.as_str().to_string(), val_str.to_string());
            }
        }
        let text = resp
            .text()
            .await
            .map_err(|e| IfaError::Custom(format!("Response error: {}", e)))?;
        Ok((status, resp_headers, text))
    }

    /// TCP listen (dè)
    pub async fn de(&self, addr: &str) -> IfaResult<TcpListener> {
        if self
            .esu
            .enforce_crossroads(
                &Ofun::Network {
                    domains: vec!["*".to_string()],
                },
                &format!("Òtúrá::de({})", addr),
            )
            .is_err()
        {
            return Err(IfaError::PermissionDenied("Network bind denied".into()));
        }

        TcpListener::bind(addr)
            .await
            .map_err(|e| IfaError::Custom(format!("Bind error: {}", e)))
    }

    /// TCP connect (sọ̀rọ̀)
    pub async fn soro(&self, addr: &str) -> IfaResult<TcpStream> {
        // Extract host
        let host = addr.split(':').next().unwrap_or(addr);
        if !self.ṣàyẹ̀wò(host) {
            return Err(IfaError::SsrfBlocked(host.to_string()));
        }

        TcpStream::connect(addr)
            .await
            .map_err(|e| IfaError::ConnectionFailed(e.to_string()))
    }
}

#[cfg(feature = "network")]
pub struct TcpListenerResource {
    pub listener: tokio::net::TcpListener,
}

#[cfg(feature = "network")]
pub struct TcpStreamResource {
    pub stream: std::sync::Mutex<tokio::net::TcpStream>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox_shim::CapabilitySet;

    #[test]
    fn test_ssrf_protection() {
        // Create Otura with network capabilities granted for test domains
        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::Network {
            domains: vec!["example.com".to_string(), "8.8.8.8".to_string()],
        });
        let otura = Otura::new(crate::Esu::new(caps));

        // Should block (localhost blocked even with capability due to SSRF protection)
        assert!(!otura.ṣàyẹ̀wò("localhost"));
        assert!(!otura.ṣàyẹ̀wò("127.0.0.1"));
        assert!(!otura.ṣàyẹ̀wò("169.254.169.254"));

        // Should allow (granted in capability)
        assert!(otura.ṣàyẹ̀wò("example.com"));
        assert!(otura.ṣàyẹ̀wò("8.8.8.8"));
    }
}
