use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
pub type Hosts = BTreeMap<String, Ipv4Addr>;
pub type Results = BTreeMap<String, Vec<u64>>;
pub const AUTO: &str = "Automática";

pub fn median(v: &[u64]) -> u64 {
    let m = v.len() / 2;
    if v.len().is_multiple_of(2) {
        v[m].midpoint(v[m - 1])
    } else {
        v[m]
    }
}
pub fn best(r: &Results) -> Option<&str> {
    r.iter()
        .filter(|(_, v)| !v.is_empty())
        .min_by_key(|(_, v)| (std::cmp::Reverse(v.len()), median(v)))
        .map(|(n, _)| n.as_str())
}
fn login(bytes: &[u8]) -> bool {
    let s = String::from_utf8_lossy(bytes);
    s.starts_with("HTTP/1.1 200 ")
        && s.split_once("\r\n\r\n")
            .is_some_and(|(_, body)| body.contains("<title>GLKVM</title>"))
}
// Discovery reads only the public page. No browser cookies or credentials.
async fn sample(ip: Ipv4Addr, tls: &tokio_native_tls::TlsConnector) -> Option<u64> {
    let start = Instant::now();
    let tcp = TcpStream::connect((ip, 443)).await.ok()?;
    let mut stream = tls.connect(&ip.to_string(), tcp).await.ok()?;
    stream
        .write_all(format!("GET / HTTP/1.1\r\nHost: {ip}\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .ok()?;
    let mut buf = [0; 8192];
    let mut len = 0;
    while len < buf.len() {
        let n = stream.read(&mut buf[len..]).await.ok()?;
        if n == 0 {
            break;
        }
        len += n;
        if login(&buf[..len]) {
            return Some(start.elapsed().as_micros() as u64);
        }
    }
    None
}
pub fn scan(hosts: Hosts, attempts: usize) -> Results {
    let tls = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .expect("TLS");
    let tls = tokio_native_tls::TlsConnector::from(tls);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut jobs = tokio::task::JoinSet::new();
            for (name, ip) in hosts {
                let tls = tls.clone();
                jobs.spawn(async move {
                    let mut times = vec![];
                    for _ in 0..attempts {
                        match timeout(Duration::from_secs(2), sample(ip, &tls)).await {
                            Ok(Some(us)) => times.push(us),
                            Ok(None) => continue,
                            Err(_) if times.is_empty() => break,
                            _ => {}
                        }
                    }
                    times.sort_unstable();
                    (name, times)
                });
            }
            let mut r = Results::new();
            while let Some(Ok((n, v))) = jobs.join_next().await {
                r.insert(n, v);
            }
            r
        })
}
pub fn summary(r: &Results) -> String {
    r.iter()
        .map(|(n, v)| {
            if v.is_empty() {
                format!("{n} · sin respuesta")
            } else {
                format!("{n} · {:.1} ms", median(v) as f64 / 1000.)
            }
        })
        .collect::<Vec<_>>()
        .join("    ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reliability_first() {
        let r = Results::from([("a".into(), vec![1, 2]), ("b".into(), vec![10, 11, 12])]);
        assert_eq!(best(&r), Some("b"));
    }
    #[test]
    fn median_breaks_ties() {
        let r = Results::from([("a".into(), vec![1, 2, 100]), ("b".into(), vec![3, 4, 5])]);
        assert_eq!(best(&r), Some("a"));
        assert_eq!(median(&[10, 20]), 15);
    }
    #[test]
    fn unavailable() {
        assert_eq!(best(&Results::from([("x".into(), vec![])])), None);
    }
    #[test]
    fn login_only() {
        assert!(login(b"HTTP/1.1 200 OK\r\n\r\n<title>GLKVM</title>"));
        assert!(!login(
            b"HTTP/1.1 403 Forbidden\r\n\r\n<title>GLKVM</title>"
        ));
        assert!(!login(b"HTTP/1.1 200 OK\r\n\r\nother"));
    }
}
