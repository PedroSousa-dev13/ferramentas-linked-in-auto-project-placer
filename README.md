# Ferramentas LinkedIn

Aplicação desktop (Tauri v2 + Rust) que transforma um repositório Git local num post do
LinkedIn: indexa o projeto, gera a descrição com um LLM (BYOK), captura screenshots da app
a correr, deixa rever tudo e só publica após confirmação explícita. Nada é publicado sem o
gate de aprovação; as chaves ficam no Windows Credential Manager.

## Instalar (utilizador)

Requisitos: Windows 10/11 x64 e WebView2 (incluído no Windows 11; o instalador NSIS baixa
o runtime se necessário).

- **MSI:** `Ferramentas LinkedIn_0.1.0_x64_en-US.msi` (instalação gerida, atualizações por substituição).
- **NSIS:** `Ferramentas LinkedIn_0.1.0_x64-setup.exe` (assistente de instalação, desinstalação limpa).

Os instaladores saem em `target/release/bundle/` após compilar a partir do fonte (ver abaixo);
não há assinatura de código ainda (Q-10 em aberto), pelo que o SmartScreen pode avisar no
primeiro arranque — é esperado enquanto não há certificado.

Dados da app em `%APPDATA%\com.pedrosousa.ferramentas-linkedin` (DB SQLite, media, logs).
Segredos (chaves LLM, tokens LinkedIn) só no keyring do sistema — nunca na DB nem nos logs.

## Compilar a partir do fonte

Requisitos: Rust stable, Node 20+, e um checkout do repositório.

```sh
cd frontend && npm install && cd ..
npx @tauri-apps/cli build        # a partir da raiz do repositório
```

O CLI deteta `crates/app` (config Tauri) e `frontend` (UI React/Vite). Resultado em
`target/release/bundle/{msi,nsis}/`. Para desenvolvimento: `npx @tauri-apps/cli dev`
(arranca o Vite em `http://localhost:5173` e a janela com hot-reload).

## Testes

```sh
cargo test --workspace                          # suíte completa (SQLite em memória, mocks HTTP)
cargo test -p storage -- --ignored              # keyring real (Windows Credential Manager)
cd frontend && npm run build                    # tsc + vite
```

O teste `keyring_real_guarda_le_e_apaga` está ignorado por defeito porque toca no keyring do
sistema; correr só em máquina própria.

## Estrutura

`crates/domain` (tipos e gates) · `crates/storage` (SQLite + keyring) · `crates/git-index`
(indexação) · `crates/llm` (adaptadores BYOK) · `crates/media` (captura e pipeline de imagem)
· `crates/publish` (LinkedIn: OAuth PKCE + Posts API) · `crates/app` (comandos Tauri) ·
`frontend` (UI React).

Documentação de planeamento e decisões: cofre Obsidian do projeto (fora do repositório).