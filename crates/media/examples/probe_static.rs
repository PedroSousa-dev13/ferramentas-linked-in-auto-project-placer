//! Probe da escada determinista (ADR-020): simula um projeto sem servidor de
//! dev (tipo CensuraAi) — deteta o tipo, constrói o output se faltar, serve-o
//! localmente e tira os prints. Sem chave de API e sem tocar no laço da LLM.
//! Uso:
//!   cargo run -p media --example probe_static -- "<pasta do projeto>"
//! Sem argumentos, cria um projeto de exemplo num diretório temporário.
use std::path::{Path, PathBuf};

use domain::Viewport;
use media::{StaticSite, find_browser, run_to_completion, screenshot_pages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);

    // Projeto de exemplo: extensão de browser sem output construído — o build
    // é que cria o dist/ (o caso CensuraAi do dono).
    let fixture;
    let root: PathBuf = match args.next() {
        Some(path) => Path::new(&path).to_path_buf(),
        None => {
            fixture = tempfile::tempdir()?;
            let root = fixture.path().to_path_buf();
            std::fs::write(
                root.join("package.json"),
                // build sem ferramentas: escreve o output com o node que já existe.
                r#"{"name":"extensao","scripts":{"build":"node build.js"}}"#,
            )?;
            std::fs::write(
                root.join("build.js"),
                concat!(
                    "const fs=require('fs');fs.mkdirSync('dist');",
                    "fs.writeFileSync('dist/index.html','<h1>popup da extensão</h1>');",
                    "fs.writeFileSync('dist/opcoes.html','<h1>opções da extensão</h1>');",
                ),
            )?;
            root
        }
    };

    println!("[probe-static] projeto: {}", root.display());
    let facts = git_index::inspect(&root);
    println!(
        "[probe-static] tipo detetado: {} · output: {} · build: {:?}",
        facts.kind.label(),
        facts.static_dir.unwrap_or("(nenhum)"),
        facts.build_script
    );
    assert_eq!(facts.kind, git_index::ProjectKind::StaticSite);

    // A escada determinista (1): sem output, constrói-se com o script de build.
    let out_dir = match facts.static_dir {
        Some(dir) => dir.to_owned(),
        None => {
            let build = vec![
                facts.package_manager.to_string(),
                "run".to_string(),
                facts.build_script.clone().unwrap(),
            ];
            println!("[probe-static] a construir o output: {}", build.join(" "));
            let out = run_to_completion(&build, &root.to_string_lossy(), 300).await?;
            println!("[probe-static] build diz: {}", out.trim());
            git_index::existing_static_dir(&root)
                .expect("o build devia produzir pasta servível")
                .to_owned()
        }
    };

    // A escada determinista (2): serve o output estático — sem LLM.
    let (site, url) = StaticSite::serve(&root.join(&out_dir)).await?;
    println!("[probe-static] a servir {url} (output: {out_dir}/)");

    let browser = find_browser().expect("browser");
    println!("[probe-static] browser: {}", browser.display());
    let data_dir = std::env::temp_dir().join("probe-static-data");
    std::fs::create_dir_all(&data_dir)?;

    // As rotas detetadas no projeto (num site estático, o index.html cobre tudo).
    let pages = vec![
        String::new(),
        "/opcoes.html".to_string(),
        "/rota-de-spa".to_string(),
    ];
    let images = screenshot_pages(
        &browser.to_string_lossy(),
        &data_dir,
        &url,
        &pages,
        &[Viewport::Desktop],
        30,
    )
    .await?;
    println!("[probe-static] {} imagens capturadas:", images.len());
    for i in &images {
        println!("        {} ({} bytes)", i.stored_path, i.bytes);
    }

    drop(site);
    println!("[probe-static] servidor parado. fim.");
    Ok(())
}
