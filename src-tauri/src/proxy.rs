//! Proxy local encadeado (127.0.0.1) que autentica no proxy do perfil.
//!
//! O Chrome nao autentica SOCKS5 e, sem extensao, nao entrega usuario/senha de
//! proxy HTTP sozinho. Entao o navegador aponta para este proxy local, sem senha, e
//! ele fala com o proxy de verdade (HTTP ou SOCKS5) ja autenticado. Vale para todo o
//! trafego do perfil (paginas, workers, o proprio navegador) e a resolucao de DNS
//! fica no proxy remoto, sem vazar para a rede local.

use base64::Engine;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use tokio::io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

#[derive(Clone, Debug)]
pub struct Upstream {
    pub socks5: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

/// Proxy local em execucao; ao ser descartado, para de aceitar conexoes.
pub struct ProxyChain {
    pub port: u16,
    _stop: oneshot::Sender<()>,
}

impl ProxyChain {
    pub fn start(up: Upstream) -> io::Result<ProxyChain> {
        let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        let (tx, rx) = oneshot::channel::<()>();
        tauri::async_runtime::spawn(async move {
            let Ok(listener) = TcpListener::from_std(std_listener) else { return };
            tokio::select! {
                _ = serve(listener, up) => {}
                _ = rx => {}
            }
        });
        Ok(ProxyChain { port, _stop: tx })
    }
}

async fn serve(listener: TcpListener, up: Upstream) {
    loop {
        let Ok((client, _)) = listener.accept().await else { continue };
        let _ = client.set_nodelay(true);
        let up = up.clone();
        tokio::spawn(async move {
            let _ = handle(client, up).await;
        });
    }
}

fn basic(up: &Upstream) -> String {
    let raw = format!("{}:{}", up.username, up.password);
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw))
}

/// Le ate o fim dos cabecalhos; devolve (cabecalhos, bytes que vieram junto depois deles).
async fn read_head(s: &mut TcpStream) -> io::Result<(String, Vec<u8>)> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..pos + 4]).to_string();
            return Ok((head, buf[pos + 4..].to_vec()));
        }
        if buf.len() > 64 * 1024 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "cabecalho grande demais"));
        }
        let n = s.read(&mut chunk).await?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// "host:porta" ou "[v6]:porta".
fn split_host_port(hp: &str, default_port: u16) -> (String, u16) {
    if let Some(rest) = hp.strip_prefix('[') {
        if let Some((h, p)) = rest.split_once("]:") {
            return (h.to_string(), p.parse().unwrap_or(default_port));
        }
        return (rest.trim_end_matches(']').to_string(), default_port);
    }
    match hp.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
            (h.to_string(), p.parse().unwrap_or(default_port))
        }
        _ => (hp.to_string(), default_port),
    }
}

async fn handle(mut client: TcpStream, up: Upstream) -> io::Result<()> {
    let (head, leftover) = read_head(&mut client).await?;
    let first = head.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("HTTP/1.1");

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = split_host_port(target, 443);
        match open_tunnel(&up, &host, port).await {
            Ok((mut upstream, extra)) => {
                client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
                if !extra.is_empty() {
                    client.write_all(&extra).await?;
                }
                if !leftover.is_empty() {
                    upstream.write_all(&leftover).await?;
                }
                let _ = copy_bidirectional(&mut client, &mut upstream).await;
            }
            Err(e) => {
                let body = format!("Colmeia: falha no proxy do perfil: {e}");
                let resp = format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                client.write_all(resp.as_bytes()).await?;
            }
        }
        return Ok(());
    }

    // HTTP simples (http://...): um pedido por conexao, para sempre poder anexar a autenticacao
    let url = target.strip_prefix("http://").unwrap_or(target);
    let (authority, path) = match url.find('/') {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, "/"),
    };
    let (host, port) = split_host_port(authority, 80);
    let kept: Vec<&str> = head
        .lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let k = l.split(':').next().unwrap_or("").to_ascii_lowercase();
            !matches!(k.as_str(), "proxy-connection" | "connection" | "proxy-authorization")
        })
        .collect();

    let mut upstream;
    let mut request = String::new();
    if up.socks5 {
        upstream = socks5_connect(&up, &host, port).await?;
        request.push_str(&format!("{method} {path} {version}\r\n"));
    } else {
        upstream = TcpStream::connect((up.host.as_str(), up.port)).await?;
        request.push_str(&format!("{method} {target} {version}\r\n"));
        if !up.username.is_empty() {
            request.push_str(&format!("Proxy-Authorization: {}\r\n", basic(&up)));
        }
    }
    for l in kept {
        request.push_str(l);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n\r\n");
    upstream.write_all(request.as_bytes()).await?;
    if !leftover.is_empty() {
        upstream.write_all(&leftover).await?;
    }
    let _ = copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

/// Abre um tunel TCP ate host:porta passando pelo proxy do perfil.
async fn open_tunnel(up: &Upstream, host: &str, port: u16) -> io::Result<(TcpStream, Vec<u8>)> {
    if up.socks5 {
        return Ok((socks5_connect(up, host, port).await?, Vec::new()));
    }
    let mut s = TcpStream::connect((up.host.as_str(), up.port)).await?;
    let hp = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut req = format!("CONNECT {hp} HTTP/1.1\r\nHost: {hp}\r\n");
    if !up.username.is_empty() {
        req.push_str(&format!("Proxy-Authorization: {}\r\n", basic(up)));
    }
    req.push_str("Proxy-Connection: keep-alive\r\n\r\n");
    s.write_all(req.as_bytes()).await?;
    let (head, extra) = read_head(&mut s).await?;
    let status = head.lines().next().unwrap_or("");
    if status.split_whitespace().nth(1) == Some("200") {
        Ok((s, extra))
    } else {
        Err(io::Error::new(io::ErrorKind::ConnectionRefused, format!("o proxy respondeu: {status}")))
    }
}

/// Cliente SOCKS5 (RFC 1928) com usuario/senha opcional (RFC 1929).
async fn socks5_connect(up: &Upstream, host: &str, port: u16) -> io::Result<TcpStream> {
    let err = |m: &str| io::Error::new(io::ErrorKind::Other, m.to_string());
    let mut s = TcpStream::connect((up.host.as_str(), up.port)).await?;
    let with_auth = !up.username.is_empty();
    if with_auth {
        s.write_all(&[5, 2, 0, 2]).await?;
    } else {
        s.write_all(&[5, 1, 0]).await?;
    }
    let mut r = [0u8; 2];
    s.read_exact(&mut r).await?;
    if r[0] != 5 {
        return Err(err("resposta SOCKS5 invalida"));
    }
    match r[1] {
        0 => {}
        2 => {
            let (u, p) = (up.username.as_bytes(), up.password.as_bytes());
            if u.len() > 255 || p.len() > 255 {
                return Err(err("usuario ou senha do proxy longos demais"));
            }
            let mut a = vec![1u8, u.len() as u8];
            a.extend_from_slice(u);
            a.push(p.len() as u8);
            a.extend_from_slice(p);
            s.write_all(&a).await?;
            let mut ar = [0u8; 2];
            s.read_exact(&mut ar).await?;
            if ar[1] != 0 {
                return Err(err("o proxy SOCKS5 recusou o usuario/senha"));
            }
        }
        _ => return Err(err("o proxy SOCKS5 nao aceitou nenhum metodo de autenticacao")),
    }

    let mut req = vec![5u8, 1, 0];
    if let Ok(v4) = host.parse::<Ipv4Addr>() {
        req.push(1);
        req.extend_from_slice(&v4.octets());
    } else if let Ok(v6) = host.parse::<Ipv6Addr>() {
        req.push(4);
        req.extend_from_slice(&v6.octets());
    } else {
        if host.len() > 255 {
            return Err(err("nome de host longo demais"));
        }
        req.push(3);
        req.push(host.len() as u8);
        req.extend_from_slice(host.as_bytes());
    }
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await?;

    let mut h = [0u8; 4];
    s.read_exact(&mut h).await?;
    if h[1] != 0 {
        return Err(err(&format!("SOCKS5 recusou a conexao (codigo {})", h[1])));
    }
    let skip = match h[3] {
        1 => 4 + 2,
        4 => 16 + 2,
        3 => {
            let mut l = [0u8; 1];
            s.read_exact(&mut l).await?;
            l[0] as usize + 2
        }
        _ => return Err(err("resposta SOCKS5 invalida")),
    };
    let mut rest = vec![0u8; skip];
    s.read_exact(&mut rest).await?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_host_e_porta() {
        assert_eq!(split_host_port("exemplo.com:8443", 443), ("exemplo.com".into(), 8443));
        assert_eq!(split_host_port("exemplo.com", 80), ("exemplo.com".into(), 80));
        assert_eq!(split_host_port("[::1]:9000", 80), ("::1".into(), 9000));
        assert_eq!(split_host_port("[2001:db8::1]", 443), ("2001:db8::1".into(), 443));
    }

    #[test]
    fn autenticacao_basic() {
        let up = Upstream { socks5: false, host: "h".into(), port: 1, username: "colmeia".into(), password: "s3cr3t".into() };
        assert_eq!(basic(&up), "Basic Y29sbWVpYTpzM2NyM3Q=");
    }
}
