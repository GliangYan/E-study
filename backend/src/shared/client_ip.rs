//! Where a request came from, as far as this service can tell.
//!
//! By default the answer is the address on the other end of the TCP
//! connection. Only a deployment that sits behind a proxy it controls may turn
//! on `trust_forwarded_for` and read `X-Forwarded-For`; that proxy must
//! overwrite the header, because a client is free to send any value it likes.

use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::ConnectInfo,
    http::{header::FORWARDED, request::Parts},
};

/// The address to blame for this request, for rate limits and logs.
///
/// `None` when the server was not told the peer address (an in-process test,
/// for example). Callers record "unknown" rather than guessing.
pub fn client_ip(parts: &Parts, trust_forwarded_for: bool) -> Option<IpAddr> {
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    if !trust_forwarded_for {
        return peer;
    }
    parts
        .headers
        .get(FORWARDED)
        .and_then(|value| value.to_str().ok())
        .and_then(first_address)
        .or(peer)
}

/// The first address of a comma-separated list, which is the one the client
/// spoke to. Proxies write bare addresses and `address:port` alike.
fn first_address(header: &str) -> Option<IpAddr> {
    let first = header.split(',').next()?.trim();
    if let Some(bracketed) = first.strip_prefix('[') {
        return bracketed.split(']').next()?.parse().ok();
    }
    match first.rsplit_once(':') {
        Some((address, port))
            if !address.contains(':')
                && !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            address.parse().ok()
        }
        _ => first.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, http::header::FORWARDED};
    use std::net::Ipv4Addr;

    const PEER: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), 51514);

    fn request_parts(peer: bool, forwarded: Option<&str>) -> Parts {
        let mut parts = Request::builder()
            .uri("/")
            .body(())
            .expect("request")
            .into_parts()
            .0;
        if peer {
            parts.extensions.insert(ConnectInfo(PEER));
        }
        if let Some(value) = forwarded {
            parts
                .headers
                .insert(FORWARDED, value.parse().expect("header value"));
        }
        parts
    }

    fn ip(text: &str) -> Option<IpAddr> {
        Some(text.parse().expect("an address"))
    }

    #[test]
    fn uses_the_peer_address() {
        assert_eq!(
            client_ip(&request_parts(true, None), false),
            ip("127.0.0.1")
        );
    }

    #[test]
    fn ignores_forwarded_headers_unless_the_deployment_says_otherwise() {
        // A client can send any header it likes. Behind no proxy it must not
        // get to choose what the login log says about it.
        let parts = request_parts(true, Some("8.8.8.8"));
        assert_eq!(client_ip(&parts, false), ip("127.0.0.1"));
    }

    #[test]
    fn takes_the_first_address_listed_when_forwarded_headers_are_trusted() {
        let parts = request_parts(true, Some("203.0.113.7, 10.0.0.1, 10.0.0.2"));
        assert_eq!(client_ip(&parts, true), ip("203.0.113.7"));
    }

    #[test]
    fn understands_address_forms_proxies_write() {
        let parts = request_parts(true, Some("[2001:db8::1]:443, 10.0.0.1"));
        assert_eq!(client_ip(&parts, true), ip("2001:db8::1"));
        let parts = request_parts(true, Some("198.51.100.9:8443"));
        assert_eq!(client_ip(&parts, true), ip("198.51.100.9"));
    }

    #[test]
    fn falls_back_to_the_peer_when_the_header_is_garbage() {
        let parts = request_parts(true, Some("unknown, 10.0.0.1"));
        assert_eq!(client_ip(&parts, true), ip("127.0.0.1"));
        let parts = request_parts(true, Some(""));
        assert_eq!(client_ip(&parts, true), ip("127.0.0.1"));
    }

    #[test]
    fn answers_none_when_nothing_is_known_about_the_peer() {
        assert_eq!(client_ip(&request_parts(false, None), false), None);
        assert_eq!(
            client_ip(&request_parts(false, Some("8.8.8.8")), true),
            ip("8.8.8.8")
        );
    }
}
