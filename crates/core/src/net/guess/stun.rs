//! The quickest way to learn which port the router has opened: one packet
//! there and one back (RFC 8489). The port is old news in half a second.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::timeout;

const MAGIC: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const QUESTION: [u8; 4] = [0, 1, 0, 0];
const ANSWER: [u8; 2] = [1, 1];
const XOR_MAPPED_ADDRESS: u16 = 0x20;
const HEADER: usize = 20;
/// Packets get lost. The same question again does not open another port.
const AGAIN: Duration = Duration::from_millis(100);

/// The router has never seen this socket, so it opens a new port.
pub async fn ask(server: SocketAddr, patience: Duration) -> Option<SocketAddrV4> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    socket.connect(server).await.ok()?;
    let mut id = [0; 12];
    getrandom::fill(&mut id).ok()?;
    let question = [&QUESTION[..], &MAGIC, &id].concat();
    let asking = async {
        let mut bytes = [0; 512];
        loop {
            socket.send(&question).await.ok()?;
            while let Ok(len) = timeout(AGAIN, socket.recv(&mut bytes)).await {
                if let Some(seen) = answer(&bytes[..len.ok()?], &id) {
                    return Some(seen);
                }
            }
        }
    };
    timeout(patience, asking).await.ok()?
}

fn answer(bytes: &[u8], id: &[u8; 12]) -> Option<SocketAddrV4> {
    let (header, mut rest) = bytes.split_at_checked(HEADER)?;
    if header[..2] != ANSWER || header[4..8] != MAGIC || header[8..] != *id {
        return None;
    }
    loop {
        let (head, after) = rest.split_first_chunk::<4>()?;
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let len = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let value = after.get(..len)?;
        if kind == XOR_MAPPED_ADDRESS {
            let [_, 1, port @ .., a, b, c, d] = <[u8; 8]>::try_from(value).ok()? else {
                return None;
            };
            let port = u16::from_be_bytes(port) ^ u16::from_be_bytes([MAGIC[0], MAGIC[1]]);
            let ip = u32::from_be_bytes([a, b, c, d]) ^ u32::from_be_bytes(MAGIC);
            return Some(SocketAddrV4::new(ip.into(), port));
        }
        rest = after.get(len.next_multiple_of(4)..)?;
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::*;

    const ID: [u8; 12] = *b"twelve bytes";
    /// 203.0.113.7:40000, hidden as the protocol wants it.
    const HIDDEN: [u8; 12] = [0, 0x20, 0, 8, 0, 1, 0xBD, 0x52, 0xEA, 0x12, 0xD5, 0x45];

    fn told(id: [u8; 12], attributes: &[&[u8]]) -> Vec<u8> {
        let attributes = attributes.concat();
        let mut bytes = vec![1, 1, 0, attributes.len() as u8, 0x21, 0x12, 0xA4, 0x42];
        bytes.extend(id);
        bytes.extend(attributes);
        bytes
    }

    #[test]
    fn port_is_read_from_the_answer() {
        let here = Some(SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 7), 40_000));
        assert_eq!(answer(&told(ID, &[&HIDDEN]), &ID), here);
        // The name of the server comes first, and it takes whole words.
        let name = [0x80, 0x22, 0, 3, b'a', b'b', b'c', 0];
        assert_eq!(answer(&told(ID, &[&name, &HIDDEN]), &ID), here);
    }

    #[test]
    fn strange_answers_are_ignored() {
        let good = told(ID, &[&HIDDEN]);
        for end in 0..good.len() {
            assert_eq!(answer(&good[..end], &ID), None, "{end} bytes");
        }
        assert_eq!(answer(&good, b"another one!"), None);
        let mut refusal = good.clone();
        refusal[1] = 0x11;
        assert_eq!(answer(&refusal, &ID), None);
        let mut ipv6 = HIDDEN;
        ipv6[5] = 2;
        assert_eq!(answer(&told(ID, &[&ipv6]), &ID), None);
        let endless = [0x80, 0x22, 0xFF, 0xFF];
        assert_eq!(answer(&told(ID, &[&endless]), &ID), None);
    }

    /// Answers every question but the first ones.
    async fn server(deaf_to: usize) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut bytes = [0; 64];
            for number in 0.. {
                let (len, SocketAddr::V4(from)) = socket.recv_from(&mut bytes).await.unwrap()
                else {
                    unreachable!("it is IPv4 here");
                };
                assert_eq!((len, &bytes[..2]), (20, &[0, 1][..]));
                let id = bytes[8..20].try_into().unwrap();
                let port = (from.port() ^ 0x2112).to_be_bytes();
                let ip = (u32::from(*from.ip()) ^ 0x2112_A442).to_be_bytes();
                let hidden = [&[0, 0x20, 0, 8, 0, 1][..], &port, &ip].concat();
                if number >= deaf_to {
                    socket.send_to(&told(id, &[&hidden]), from).await.unwrap();
                }
            }
        });
        address
    }

    #[tokio::test]
    async fn every_question_comes_from_a_new_port() {
        let server = server(0).await;
        let first = ask(server, Duration::from_secs(5)).await.unwrap();
        let second = ask(server, Duration::from_secs(5)).await.unwrap();
        assert_eq!(*first.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(first.port(), second.port());
    }

    #[tokio::test]
    async fn lost_packet_is_sent_again() {
        let server = server(2).await;
        assert!(ask(server, Duration::from_secs(5)).await.is_some());
    }

    #[tokio::test]
    async fn silent_server_does_not_hold_us_up() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let begun = Instant::now();
        let patience = Duration::from_millis(50);
        assert_eq!(ask(silent.local_addr().unwrap(), patience).await, None);
        assert!(begun.elapsed() < Duration::from_secs(5));
    }
}
