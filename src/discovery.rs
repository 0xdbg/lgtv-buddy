use anyhow::Result;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};
use tokio::{
    net::UdpSocket,
    time::{Instant, timeout_at},
};

const TARGET: &str = "urn:lge-com:service:webos-second-screen:1";
const GROUP: &str = "239.255.255.250:1900";

#[derive(Serialize)]
pub struct Discovered {
    pub address: IpAddr,
    location: Option<String>,
    server: Option<String>,
}

pub async fn discover(seconds: u64) -> Result<Vec<Discovered>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let request = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {GROUP}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {TARGET}\r\n\r\n"
    );
    socket.send_to(request.as_bytes(), GROUP).await?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut buffer = [0; 8192];
    let mut found = BTreeMap::new();
    while let Ok(received) = timeout_at(deadline, socket.recv_from(&mut buffer)).await {
        let (length, sender) = received?;
        if let Ok(reply) = std::str::from_utf8(&buffer[..length])
            && let Some(device) = parse_reply(reply, sender.ip())
        {
            found.insert(sender.ip(), device);
        }
    }
    Ok(found.into_values().collect())
}

fn parse_reply(reply: &str, address: IpAddr) -> Option<Discovered> {
    let mut lines = reply.lines();
    if lines.next()?.split_ascii_whitespace().nth(1)? != "200" {
        return None;
    }
    let mut headers = BTreeMap::new();
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        headers.insert(name.trim().to_ascii_lowercase(), value.trim());
    }
    if !headers.get("st")?.eq_ignore_ascii_case(TARGET) {
        return None;
    }
    Some(Discovered {
        address,
        location: headers.get("location").map(|value| (*value).to_owned()),
        server: headers.get("server").map(|value| (*value).to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssdp_parser_accepts_only_webos_responses() {
        let address = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let reply = format!("HTTP/1.1 200 OK\r\nsT: {TARGET}\r\nLOCATION: http://127.0.0.1/tv\r\n");
        let device = parse_reply(&reply, address).unwrap();
        assert_eq!(device.address, address);
        assert_eq!(device.location.as_deref(), Some("http://127.0.0.1/tv"));
        assert!(parse_reply("HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\n", address).is_none());
    }
}
