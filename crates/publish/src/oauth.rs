use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain::DomainError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use url::Url;
use uuid::Uuid;

const AUTH_URL: &str = "https://www.linkedin.com/oauth/v2/authorization";
const TOKEN_URL: &str = "https://www.linkedin.com/oauth/v2/accessToken";
const PROFILE_URL: &str = "https://api.linkedin.com/v2/userinfo";
pub const SCOPE: &str = "w_member_social";

#[derive(Debug, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub expires_in: u64,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

/// Estado necessário entre o pedido de autorização e o callback.
pub struct PendingAuth {
    pub verifier: String,
    pub state: String,
    pub redirect_uri: String,
    pub receiver: oneshot::Receiver<Result<String, String>>,
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn urlencoded(value: &str) -> String {
    Url::parse_with_params("https://example.com/", [("v", value)])
        .map(|url| {
            url.query()
                .and_then(|query| query.strip_prefix("v="))
                .unwrap_or("")
                .to_owned()
        })
        .unwrap_or_default()
}

/// 🔎 OAuth 2.0 authorization code + PKCE (S256), scope `w_member_social`.
pub fn authorization_url(
    client_id: &str,
    redirect_uri: &str,
    verifier: &str,
    state: &str,
) -> String {
    format!(
        "{AUTH_URL}?response_type=code&client_id={}&redirect_uri={}&state={}&scope={}&code_challenge={}&code_challenge_method=S256",
        urlencoded(client_id),
        urlencoded(redirect_uri),
        urlencoded(state),
        urlencoded(SCOPE),
        urlencoded(&challenge(verifier)),
    )
}

/// Servidor loopback que recebe um único callback e devolve o código de autorização.
pub async fn begin_listener()
-> Result<(String, oneshot::Receiver<Result<String, String>>), DomainError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| DomainError::Provider(format!("não foi possível abrir o callback: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DomainError::Provider(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (sender, receiver) = oneshot::channel();

    tokio::spawn(async move {
        let result = async {
            let (mut socket, _) = listener
                .accept()
                .await
                .map_err(|e| format!("callback falhado: {e}"))?;
            let mut buffer = [0u8; 8192];
            let size = socket
                .read(&mut buffer)
                .await
                .map_err(|e| format!("callback ilegível: {e}"))?;
            let request = String::from_utf8_lossy(&buffer[..size]);
            let path = request
                .split_whitespace()
                .nth(1)
                .ok_or_else(|| "pedido sem caminho".to_owned())?;
            let url = Url::parse(&format!("http://localhost{path}"))
                .map_err(|e| format!("URL de callback inválida: {e}"))?;
            let mut code = None;
            let mut received_state = None;
            for (key, value) in url.query_pairs() {
                if key == "code" {
                    code = Some(value.into_owned());
                } else if key == "state" {
                    received_state = Some(value.into_owned());
                }
            }
            let body = if code.is_some() {
                "<html><body><h1>Autorização concluída</h1><p>Podes fechar esta janela.</p></body></html>"
            } else {
                "<html><body><h1>Autorização recusada</h1></body></html>"
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let code = code.ok_or_else(|| "o LinkedIn não devolveu um código".to_owned())?;
            Ok::<(String, Option<String>), String>((code, received_state))
        }
        .await;

        let _ = sender.send(result.map(|(code, _)| code));
    });

    Ok((redirect_uri, receiver))
}

pub async fn exchange_code(
    client_id: &str,
    client_secret: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<TokenResponse, DomainError> {
    let client = reqwest::Client::new();
    let response = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| DomainError::Provider(format!("token: {e}")))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| DomainError::Provider(e.to_string()))?;
    if !status.is_success() {
        return Err(DomainError::Provider(format!(
            "token HTTP {status}: {}",
            body.chars().take(300).collect::<String>()
        )));
    }
    serde_json::from_str(&body).map_err(|e| DomainError::Provider(format!("token JSON: {e}")))
}

/// Devolve `(nome, urn:li:person:{id})`. Não pede `r_member_social` (restrita).
pub async fn fetch_profile(token: &str) -> Result<(String, String), DomainError> {
    let response = reqwest::Client::new()
        .get(PROFILE_URL)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Provider(format!("perfil: {e}")))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| DomainError::Provider(e.to_string()))?;
    if !status.is_success() {
        return Err(DomainError::Provider(format!(
            "perfil HTTP {status}: {}",
            body.chars().take(300).collect::<String>()
        )));
    }
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| DomainError::Provider(e.to_string()))?;
    let sub = value
        .get("sub")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| DomainError::Provider("perfil sem 'sub'".into()))?;
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Conta LinkedIn")
        .to_owned();
    Ok((name, format!("urn:li:person:{sub}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_tem_pkce_e_scope() {
        let verifier = random_token();
        let url = authorization_url("id", "http://127.0.0.1:1/callback", &verifier, "estado");
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("w_member_social"));
        assert!(url.contains("estado"));
    }

    #[tokio::test]
    async fn callback_devolve_codigo() {
        let (uri, receiver) = begin_listener().await.unwrap();
        let port: u16 = uri
            .rsplit(':')
            .next()
            .unwrap()
            .trim_end_matches("/callback")
            .parse()
            .unwrap();
        let client = reqwest::Client::new();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let _ = client
                .get(format!("http://127.0.0.1:{port}/callback?code=abc&state=x"))
                .send()
                .await;
        });
        let code = receiver.await.unwrap().unwrap();
        assert_eq!(code, "abc");
    }
}
