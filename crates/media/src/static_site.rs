//! Servidor de ficheiros estático mínimo, para capturar projetos sem servidor
//! de desenvolvimento (ADR-020): serve o output já construído (`dist/`,
//! `build/`, …) em `127.0.0.1`, numa porta efêmera. Implementado no workspace
//! sobre tokio — sem dependências novas.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use domain::DomainError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// Servidor local de ficheiros. Sem processo filho: parar = abortar o accept.
pub struct StaticSite {
    accept: JoinHandle<()>,
}

impl StaticSite {
    /// Serve `root` (diretório de output estático) em `http://127.0.0.1:<porta>`.
    pub async fn serve(root: &Path) -> Result<(Self, String), DomainError> {
        let root = std::fs::canonicalize(root)
            .map_err(|e| DomainError::Capture(format!("pasta de output servível: {e}")))?;
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| DomainError::Capture(format!("não foi possível ouvir localhost: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| DomainError::Capture(format!("porta local desconhecida: {e}")))?
            .port();
        let root = Arc::new(root);
        let accept = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let root = Arc::clone(&root);
                tokio::spawn(async move {
                    let _ = handle(stream, &root).await;
                });
            }
        });
        Ok((Self { accept }, format!("http://127.0.0.1:{port}")))
    }
}

impl Drop for StaticSite {
    fn drop(&mut self) {
        self.accept.abort();
    }
}

/// Resposta HTTP completa: `(status, content-type, corpo)`.
type Response = (u16, &'static str, Vec<u8>);

/// Atende uma ligação: um pedido simples (GET/HEAD), resposta e fecho.
async fn handle(mut stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    let mut read = 0usize;
    loop {
        let n = stream.read(&mut buf[read..]).await?;
        if n == 0 {
            return Ok(());
        }
        read += n;
        if buf[..read].windows(4).any(|w| w == b"\r\n\r\n") || read == buf.len() {
            break;
        }
    }

    let request = String::from_utf8_lossy(&buf[..read]).into_owned();
    let mut parts = request.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return respond(
            &mut stream,
            400,
            "text/plain; charset=utf-8",
            b"pedido invalido".to_vec(),
            false,
        )
        .await;
    };
    let head_only = method == "HEAD";
    let (status, content_type, body) = match method {
        "GET" | "HEAD" => resolve(root, target).await,
        _ => (
            405,
            "text/plain; charset=utf-8",
            b"metodo nao permitido".to_vec(),
        ),
    };
    respond(&mut stream, status, content_type, body, head_only).await
}

/// Escreve a resposta (sem corpo em HEAD) e fecha a ligação.
async fn respond(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: Vec<u8>,
    head_only: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if !head_only {
        stream.write_all(&body).await?;
    }
    stream.flush().await
}

/// Traduz o caminho do pedido no ficheiro a servir, com fallback de SPA
/// (rota sem extensão que não existe → `index.html` da raiz).
async fn resolve(root: &Path, target: &str) -> Response {
    let file = match target_path(root, target) {
        Some(path) if path.is_dir() => {
            let index = path.join("index.html");
            index.is_file().then_some(index)
        }
        Some(path) if path.is_file() => Some(path),
        _ => {
            let extension = Path::new(target.split(['?', '#']).next().unwrap_or("/")).extension();
            if extension.is_none() {
                let index = root.join("index.html");
                index.is_file().then_some(index)
            } else {
                None
            }
        }
    };
    match file {
        Some(path) => {
            let content_type = content_type(&path);
            match tokio::fs::read(&path).await {
                Ok(body) => (200, content_type, body),
                Err(_) => not_found(),
            }
        }
        None => not_found(),
    }
}

/// Caminho canónico dentro de `root` para o pedido, ou `None` se o alvo
/// escapar da raiz (traversal percent-encoded incluído) ou não existir.
fn target_path(root: &Path, target: &str) -> Option<PathBuf> {
    let decoded = percent_decode(target.split(['?', '#']).next().unwrap_or("/"))?;
    let mut relative = PathBuf::new();
    for component in decoded.split('/') {
        match component {
            "" | "." => {}
            ".." => return None,
            other => relative.push(other),
        }
    }
    let joined = root.join(relative);
    match joined.canonicalize() {
        Ok(canonical) if canonical.starts_with(root) => Some(canonical),
        _ => None,
    }
}

/// Decodifica `%XX`; devolve `None` se o resultado não for UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len()
                && bytes[i + 1].is_ascii_hexdigit()
                && bytes[i + 2].is_ascii_hexdigit() =>
            {
                out.push((hex(bytes[i + 1])? << 4) | hex(bytes[i + 2])?);
                i += 3;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn not_found() -> Response {
    (404, "text/plain; charset=utf-8", b"nao encontrado".to_vec())
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" | "avif" | "bmp" | "ico" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, content: &str) {
        let target = dir.join(name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    async fn get(port: u16, path: &str) -> (u16, String, String) {
        let response = reqwest::get(format!("http://127.0.0.1:{port}{path}"))
            .await
            .unwrap();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let body = response.text().await.unwrap();
        (status, content_type, body)
    }

    /// Projeto servível: SPA com index.html na raiz, multi-página com
    /// `sobre/index.html`, assets e um segredo FORA da pasta servida.
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("dist");
        std::fs::create_dir_all(&root).unwrap();
        write(&root, "index.html", "<h1>home</h1>");
        write(&root, "assets/app.js", "console.log(1)");
        write(&root, "assets/style.css", "body{}");
        write(&root, "sobre/index.html", "<h1>sobre</h1>");
        write(dir.path(), "segredo.txt", "fora do output");
        dir
    }

    #[tokio::test]
    async fn serve_a_home_e_os_assets() {
        let dir = fixture();
        let (_site, url) = StaticSite::serve(&dir.path().join("dist")).await.unwrap();
        let port = site_port(&url);

        let (status, content_type, body) = get(port, "/").await;
        assert_eq!(status, 200);
        assert!(content_type.starts_with("text/html"));
        assert!(body.contains("home"));

        let (status, content_type, body) = get(port, "/assets/app.js").await;
        assert_eq!(status, 200);
        assert!(content_type.starts_with("text/javascript"));
        assert!(body.contains("console.log"));

        let (status, content_type, _) = get(port, "/assets/style.css").await;
        assert_eq!(status, 200);
        assert!(content_type.starts_with("text/css"));
    }

    #[tokio::test]
    async fn rota_de_spa_cai_no_index_da_raiz() {
        let dir = fixture();
        let (_site, url) = StaticSite::serve(&dir.path().join("dist")).await.unwrap();
        let port = site_port(&url);

        // Rota sem extensão e sem ficheiro: fallback de SPA.
        let (status, _, body) = get(port, "/definicoes").await;
        assert_eq!(status, 200);
        assert!(body.contains("home"));

        // Página multi-página real tem prioridade sobre o fallback.
        let (status, _, body) = get(port, "/sobre/").await;
        assert_eq!(status, 200);
        assert!(body.contains("sobre"));
    }

    #[tokio::test]
    async fn ficheiro_inexistente_devolve_404() {
        let dir = fixture();
        let (_site, url) = StaticSite::serve(&dir.path().join("dist")).await.unwrap();
        let port = site_port(&url);
        let (status, _, _) = get(port, "/falta.js").await;
        assert_eq!(status, 404);
        let (status, _, _) = get(port, "/pasta/inexistente.html").await;
        assert_eq!(status, 404);
    }

    #[tokio::test]
    async fn traversal_para_fora_do_output_e_bloqueado() {
        let dir = fixture();
        let (_site, url) = StaticSite::serve(&dir.path().join("dist")).await.unwrap();
        let port = site_port(&url);
        // Percent-encoded: o URL normalizado não esconde o `..`.
        let (status, _, _) = get(port, "/%2e%2e/segredo.txt").await;
        assert_eq!(status, 404);
    }

    fn site_port(url: &str) -> u16 {
        url.rsplit(':').next().unwrap().parse().unwrap()
    }
}
