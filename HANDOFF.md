# Colmeia — Handoff

> Documento para retomar o projeto em outra sessão sem depender de memória de conversa.
> Última atualização: 10/10/2026 · versão do app: **0.1.0**

## 1. O que é

**Colmeia** é um gerenciador de perfis de navegador **para estudo e testes de QA**,
no estilo dos navegadores anti-detect (Dolphin{Anty}, MultiLogin): vários perfis
isolados, cada um com fingerprint coerente por sistema operacional
(Windows / macOS / Linux) e proxy próprio. Uso **manual** (sem Playwright/automação).

Enquadramento: ferramenta de QA/privacidade/estudo. **Não** é objetivo (e não se
deve ajudar a) burlar o sistema anti-abuso de uma plataforma específica.

## 2. Stack e decisões

| Decisão | Escolha | Por quê |
|---|---|---|
| Shell desktop | **Tauri v2 (Rust)** | Leve (WebView2 do Windows); o dono já domina Tauri. Electron descartado por peso; .NET/WPF/Build Tools descartados. |
| UI | **React 18 + TypeScript + Vite** | Padrão do dono. |
| Navegador dos perfis | **Chrome ou Edge instalados** (`find_browser()`) | Sem Chromium embutido. |
| Persistência | `profiles.json` em `%APPDATA%/com.study.dolphi` | Simples. O `identifier` `com.study.dolphi` foi **mantido de propósito** (nome antigo "Dolphi Study"); trocar perderia os perfis existentes. |
| Porta de dev | **1430** | A 1420 é de outro projeto do dono (oo-integracao). |

## 3. Como o isolamento funciona

1. **Pasta por perfil**: `<app_data>/profiles/<id>/user-data` → `--user-data-dir`
   (cookies/storage/cache/histórico separados).
2. **Extensão MV3 gerada por perfil** em `<app_data>/profiles/<id>/ext`
   (`manifest.json`, `fp.js`, `bg.js`), carregada com `--load-extension`.
   O `fp.js` roda em `world: "MAIN"`, `run_at: document_start`, e sobrescreve:
   `navigator.*` (platform, UA, hardwareConcurrency, deviceMemory, languages),
   Client Hints (UA-CH), `screen`/`devicePixelRatio`, WebGL vendor/renderer
   "unmasked" e ruído determinístico no canvas (semente por perfil).
3. **Timezone**: variável de ambiente `TZ` no processo do navegador.
4. **Proxy**: `--proxy-server=<esquema>://host:porta` + `webRequest.onAuthRequired`
   no `bg.js` (HTTP com usuário/senha; SOCKS5 só sem autenticação — limite do Chrome).
5. **Iniciar/Parar**: o backend guarda `Mutex<HashMap<String, Child>>`. *Parar* =
   `taskkill /PID <pid> /T /F` + `child.kill()` (mata a árvore). O frontend consulta
   `running_profiles` a cada 1,5 s (fechar a janela do navegador também atualiza o botão).

## 4. Mapa do código

```
src-tauri/
  Cargo.toml            pacote `colmeia`, lib `colmeia_lib`; deps: tauri 2, serde, serde_json, rand 0.8, uuid v4
  tauri.conf.json       productName "Colmeia", janela 1280x800 (mín. 1000x620), devUrl :1430
  build.rs              tauri_build::build()  (dar `touch` aqui ao trocar ícones)
  icons/                32x32, 128x128, 128x128@2x, icon.png, icon.ico (16/32/48/256) — tile âmbar + favo
  src/main.rs           colmeia_lib::run()
  src/lib.rs            estado `Running` + comandos Tauri (abaixo)
  src/profile.rs        Proxy / Fingerprint / Profile (`#[serde(default)]`), load_all/save_all
  src/fingerprint.rs    generate(os): pacote coerente por SO (UA, platform, UA-CH, fontes, WebGL, resoluções, DPR, pt-BR, America/Sao_Paulo, seed de canvas u64)
  src/launcher.rs       find_browser(), launch(): escreve a extensão, monta args, spawn
src/
  App.tsx               estado, tema, polling, handlers (iniciar, parar, salvar, duplicar, rápido…)
  types.ts, lib.ts      tipos, OS_OPTIONS, status, helpers, localStorage (readLS/writeLS)
  icons.tsx             ícones estilo Feather + OsGlyph (Windows/Apple/Linux)
  components/           Menu (popover em portal), InlineEdit, TopBar, Rail
  views/ProfilesView.tsx  tabela (estilo Dolphin{Anty})
  views/EditorView.tsx    criar/editar perfil
  styles.css            tema escuro (padrão) + claro; acento âmbar `--accent` #f2b01e
  assets/logo.png       máscara do favo (recolorida via CSS mask)
releases/               executáveis versionados (ver §7)
```

**Comandos Tauri (`lib.rs`)**: `list_profiles`, `generate_fingerprint(os)`,
`save_profile`, `delete_profile` (mata o navegador antes), `launch_profile`
(devolve o pid; se o perfil já está vivo e há URL, abre a URL na instância existente),
`stop_profile`, `running_profiles`, `open_profile_folder`.

**Modelo `Profile`**: id, name, fingerprint (os, UA, platform, UA-CH, tela, DPR, CPU,
memória, WebGL, fontes, locale, timezone, `canvas_noise_seed` u64), proxy (tipo, host,
porta, usuário, senha), `status` (`""`/`ready`/`testing`/`blocked`), `tags`, notas.

## 5. Estado atual (v0.1.0)

Pronto e verificado:
- Tabela de perfis: Iniciar/Parar reais, badge de status (menu), notas/tags editáveis
  na linha, proxy, seleção em massa, busca (atalho `/`), filtro por SO e por tag,
  paginação, menu ⋮ (editar, duplicar com nova seed de canvas, testar no CreepJS,
  abrir pasta, excluir com confirmação), **Perfil rápido** (cria e abre) com seletor de SO.
- Editor: Geral / Sistema (segmentado + "Gerar novamente") / Rede / Fingerprint (tabela de valores).
- Tema claro/escuro (segue o Windows + toggle), rail expansível.
- Identidade visual: nome **Colmeia**, logo = favo, acento âmbar; ícone do `.exe` e do atalho.
- Executáveis em `releases/` (portátil + instalador NSIS).

## 6. Limites conhecidos (honestos)

- Injeção por JS engana checagens **em JavaScript**, mas **não** muda o fingerprint
  de **TLS (JA3/JA4)** nem o render **real** da GPU. Só um Chromium modificado resolveria.
- `--load-extension` pode mostrar aviso e o Google vem restringindo a flag.
  **Plano B**: injetar via **CDP** (`--remote-debugging-port` + `Page.addScriptToEvaluateOnNewDocument`).
- Se um perfil já estiver aberto de uma sessão anterior do app, *Iniciar* abre outra
  janela na instância existente e o botão pode continuar "Iniciar".
- `canvas_noise_seed` é **u64** (o JS arredonda ao exibir; inofensivo). **Não trocar para
  u32** sem migrar: o `profiles.json` inteiro deixaria de carregar (lista vazia).
- O logo (`1888419.png`) provavelmente é um asset do Flaticon: a licença gratuita
  exige **atribuição** se o app for distribuído.
- O rail tem só "Perfis" de propósito (sem itens falsos de menu).

## 7. Como rodar, buildar e publicar

```bash
npm install
npm run tauri dev                          # dev (porta 1430)
npm run tauri build -- --no-bundle         # só o .exe  -> src-tauri/target/release/colmeia.exe
npm run tauri build -- --bundles nsis      # instalador -> src-tauri/target/release/bundle/nsis/
```

- **Feche o app antes de rebuildar** (o `.exe` fica travado enquanto roda: `failed to remove file ...colmeia.exe, Acesso negado`).
  Se não der para fechar, buildar em outro diretório: `$env:CARGO_TARGET_DIR="C:\tmp\colmeia-target"`
  antes do comando (build completo, alguns minutos). Foi assim que os binários da v0.1.0 foram gerados.
- **Trocou ícones?** `touch src-tauri/build.rs` e rebuilde; o `build.rs` não reroda sozinho
  e o `.exe` continua com o ícone antigo. Confira com `ExtractAssociatedIcon`.
- **Atalho na área de trabalho**: `IconLocation` deve ser `colmeia.exe,0`. Apontar para o
  mesmo `icon.ico` de um atalho antigo faz o Explorer reaproveitar o ícone em cache
  (ficava laranja); depois de mudar, avise com `SHChangeNotify`.
- Os binários versionados ficam em `releases/v0.1.0/`: `Colmeia_0.1.0_x64-setup.exe` (instalador NSIS, ~1,9 MB),
  `Colmeia_0.1.0_x64-portable.exe` (~9 MB, roda direto) e `SHA256SUMS.txt`. Requer o WebView2 (já vem no Windows 11)
  e Chrome ou Edge instalados. Sem assinatura de código: o SmartScreen pode avisar. Para uma nova versão: subir `version`
  em `package.json`, `tauri.conf.json` e `Cargo.toml`, buildar e copiar para `releases/vX.Y.Z/`.
- O repositório é **privado**; o `.gitignore` exclui `node_modules`, `dist` e `src-tauri/target`.

## 8. Armadilhas de ambiente (aprendidas na prática)

- **Nunca** conectar CDP/depuração a portas "conhecidas": a **9333** é do WebView2 do
  Open Orchestrator (já aconteceu de eu navegar a janela dele por engano). Use
  `--remote-debugging-port=0` e prove a posse lendo o GUID em `DevToolsActivePort`.
- Não automatizar o mouse enquanto o dono usa o PC (cliques colidiram com o uso real).
  Prefira UI Automation (UIA) para acionar botões sem mover o cursor.
- Captura da janela real: `PrintWindow` com `SetProcessDPIAware` (senão corta); restaurar
  antes se estiver minimizada (`ShowWindow(h, 9)`).
- O harness de verificação visual usa um Chrome headless próprio com `window.__TAURI_INTERNALS__.invoke`
  mockado; está descrito em `NOTAS.md`.

## 9. Próximos passos (roadmap)

- [ ] Spoofing de enumeração de fontes (`measureText`)
- [ ] Injeção via CDP como alternativa à extensão (plano B da flag `--load-extension`)
- [ ] Locale/timezone configuráveis e coerentes com o IP do proxy
- [ ] AudioContext e WebRTC (evitar vazamento de IP)
- [ ] Importar/exportar perfis
- [ ] Gerenciador de proxies e pastas no menu lateral
- [ ] Atribuição do logo (ou trocar por arte própria) antes de qualquer distribuição pública
- [ ] Assinatura de código do `.exe` (hoje o Windows SmartScreen pode avisar)

## 10. Para retomar rápido

1. `git clone` do repositório privado e `npm install`.
2. `npm run tauri dev` e abrir "Perfil rápido" para confirmar que tudo sobe.
3. Ler `NOTAS.md` (decisões de design e histórico de bugs) antes de mexer em UI ou launcher.
4. Antes de mudar `Profile`/`Fingerprint`, lembrar que `profiles.json` existente precisa
   continuar carregando (`#[serde(default)]` em campos novos).
