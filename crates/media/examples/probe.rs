//! Probe manual de validação: simula os passos que o agente de captura dá
//! (instalar deps → arrancar servidor → detetar URL → tirar prints), num
//! projeto real. Uso:
//!   cargo run -p media --example probe -- "<caminho do projeto>" "<comando dev>"
use std::time::Duration;

use domain::Viewport;
use media::{find_browser, prepare_server, run_to_completion, screenshot_pages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let project = args.next().expect("uso: probe <projeto> <comando dev...>");
    let dev = args.collect::<Vec<_>>();
    let dev = if dev.is_empty() {
        vec!["bun".to_string(), "run".to_string(), "dev".to_string()]
    } else {
        dev
    };
    let data_dir = std::env::temp_dir().join("probe-data");
    std::fs::create_dir_all(&data_dir)?;

    println!("[probe] projeto: {project}");
    println!("[probe] comando dev: {}", dev.join(" "));

    // 1. Instalar deps (o que o agente faz quando o node_modules está corrompido).
    let t = std::time::Instant::now();
    match run_to_completion(
        &["bun".into(), "install".into(), "--force".into()],
        &project,
        300,
    )
    .await
    {
        Ok(out) => println!(
            "[probe] install ok ({}s):\n{}",
            t.elapsed().as_secs(),
            tail(&out, 25)
        ),
        Err(e) => println!("[probe] install falhou: {e}"),
    }

    // 2. Arrancar o servidor e detetar o URL (porta nova).
    let browser = find_browser().expect("browser");
    println!("[probe] browser: {}", browser.display());
    let (server, url) = prepare_server(&dev, &project, &data_dir, 60).await?;
    println!("[probe] servidor em {url} (pid {:?})", server.pid());

    // 3. Imprimir as páginas.
    let pages = vec![
        String::new(),
        "/about".to_string(),
        "/missing-page".to_string(),
    ];
    match screenshot_pages(
        &browser.to_string_lossy(),
        &data_dir,
        &url,
        &pages,
        &[Viewport::Desktop],
        30,
    )
    .await
    {
        Ok(images) => {
            println!("[probe] {} imagens capturadas:", images.len());
            for i in &images {
                println!("        {} ({} bytes)", i.stored_path, i.bytes);
            }
        }
        Err(e) => println!("[probe] captura falhou: {e}"),
    }

    server.stop().await?;
    println!("[probe] servidor parado. fim.");
    Ok(())
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}

#[allow(dead_code)]
fn _unused(_d: Duration) {}
