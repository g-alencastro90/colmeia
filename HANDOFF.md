# Colmeia — Handoff

> Documento para retomar o projeto em outra sessão sem depender de memória de conversa.
> Última atualização: 11/10/2026 · versão do app: **0.1.1** (0.1.1 = sessão preservada; ver §3 itens 6–7 e §6)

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
5. **Iniciar/Parar**: o backend guarda `Mutex<HashMap<String, Child>>` só dos navegadores que
   ele próprio abriu; o frontend consulta `running_profiles` a cada 1,5 s.
6. **Sessão preservada (v0.1.1)**: todo `Iniciar` passa `--restore-last-session` +
   `--hide-crash-restore-bubble`, então abas e janelas voltam mesmo depois de *Parar*, de fechar o
   Chrome, de o PC reiniciar ou de um encerramento forçado. `--window-size=1280,800` só vai na
   primeira abertura do perfil (sem `Default/Preferences`), para o Chrome devolver a janela ao
   tamanho/posição em que ficou. *Parar* **não mata mais**: `winproc::request_exit` posta o
   comando `IDC_EXIT` (34031, o "Sair" do menu) nas janelas do navegador, espera até 8 s e só então
   cai para `taskkill /F`. Isso grava todas as janelas/abas e descarrega os cookies em disco.
7. **Navegador de um perfil já aberto** é achado sem varrer processos: o Chrome/Edge cria uma janela
   `Chrome_MessageWindow` (message-only) cujo **título é o caminho do `--user-data-dir`**
   (`winproc::instance_pid`). Assim, se o Colmeia for fechado e reaberto com navegadores ainda de pé,
   `running_profiles` os reconhece (botão *Parar* correto) e *Parar* funciona neles. Fechar o Colmeia
   **não** fecha os navegadores.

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

- **CRÍTICO — o Google Chrome ignora `--load-extension`** (verificado em 11/10/2026 no Chrome
  142.0.7444.162: o log diz `--load-extension is not allowed in Google Chrome, ignoring.`; uma
  extensão trivial não carrega, e `--disable-features=DisableLoadExtensionCommandLineSwitch` não
  resolve). Como o `find_browser()` prefere o Chrome, **a extensão por perfil (fingerprint por
  SO, canvas, WebGL, autenticação de proxy) NÃO está sendo aplicada nos perfis abertos no Chrome**:
  um perfil "macOS" mostra `navigator.platform = Win32`. O **Edge 155 ainda carrega** a extensão
  (testado), mas os perfis existentes foram criados no Chrome e **não** devem ser abertos no Edge
  (a criptografia de cookies é presa ao navegador; os logins se perderiam). O caminho certo é o
  **plano B via CDP** (ver §9). Teste de verificação: `scratchpad/ext-test2.mjs` (extensão
  trivial + log do navegador).
- **Encerramento forçado** (PC desligando à força, queda de energia, `taskkill /F`): as abas voltam
  graças a `--restore-last-session --hide-crash-restore-bubble`, mas o Chrome só grava a sessão em
  disco alguns segundos depois da última mudança (medido: com 8 s ainda se perde, com 20 s não) e os
  cookies a cada ~30 s. Ou seja, o que foi feito nos últimos ~10–30 s antes do corte pode não voltar.
  Por isso *Parar* fecha pelo `IDC_EXIT` e só força em último caso.
- **Cookies de sessão** (sem data de validade) não sobrevivem a *Parar*/fechar: é o comportamento
  nativo do Chrome em saída limpa (só "Continuar de onde parou" os mantém, e essa preferência é
  protegida contra edição externa — testado, é revertida). Cookies persistentes e abas voltam.
  Único caminho de saída que preservou cookies de sessão nos testes: `Browser.close` via CDP.
- Injeção por JS engana checagens **em JavaScript**, mas **não** muda o fingerprint
  de **TLS (JA3/JA4)** nem o render **real** da GPU. Só um Chromium modificado resolveria.
- `canvas_noise_seed` é **u64** (o JS arredonda ao exibir; inofensivo). **Não trocar para
  u32** sem migrar: o `profiles.json` inteiro deixaria de carregar (lista vazia).
- O logo (`1888419.png`) provavelmente é um asset do Flaticon: a licença gratuita
  exige **atribuição** se o app for distribuído.
- O rail tem só "Perfis" de propósito (sem itens falsos de menu).

## 6b. Testes

`cd src-tauri && cargo test -- --ignored --nocapture --test-threads=1` roda 3 testes de ponta a ponta
(`src/e2e_tests.rs`) com o Chrome/Edge instalado, em janelas fora da tela e perfis temporários — nunca
tocam nos perfis reais:
1. *Parar* gracioso (<7 s, tipicamente ~150 ms) e a aba voltar na reabertura; navegador achado pelo
   `--user-data-dir` e readotado depois de o app "fechar".
2. Kill forçado (após 25 s) e a aba voltar.
3. Controle negativo: sem `--restore-last-session` a aba **não** volta (prova que o teste distingue).

Dica: rode com a saída redirecionada para arquivo (`> log 2>&1`); um Chrome de teste herda o pipe de
stdout e, se sobrar vivo, trava o terminal. (Os testes têm um `Guard` que mata o navegador de teste.)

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
- Os binários versionados ficam em `releases/vX.Y.Z/` (**atual: `v0.1.1`**; `v0.1.0` fica de histórico):
  `Colmeia_X.Y.Z_x64-setup.exe` (instalador NSIS, ~1,9 MB), `Colmeia_X.Y.Z_x64-portable.exe` (~9 MB, roda
  direto) e `SHA256SUMS.txt`. Requer o WebView2 (já vem no Windows 11)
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

- [ ] **Prioridade 1 — injeção via CDP** no lugar da extensão (o Chrome ignora `--load-extension`, §6):
      `--remote-debugging-port=0` por perfil (porta lida do `DevToolsActivePort`; só em 127.0.0.1),
      backend em Rust com cliente WebSocket (ex.: `tungstenite`), `Target.setAutoAttach` +
      `Page.addScriptToEvaluateOnNewDocument` com o `fp.js` já existente, `Fetch.authRequired` para
      autenticação de proxy, UA/Client Hints via `Emulation.setUserAgentOverride`, timezone via
      `Emulation.setTimezoneOverride`. Bônus: *Parar* com `Browser.close` preserva também os cookies
      de sessão. Decisão de design a confirmar com o dono: manter uma porta de depuração local aberta.
- [ ] Botão "Reabrir sessão anterior" (reabre em lote os perfis que estavam abertos antes do reboot;
      hoje cada perfil volta com as abas ao clicar *Iniciar*)
- [ ] Opção "ao fechar o Colmeia: manter navegadores abertos (padrão) / fechá-los salvando a sessão"
- [ ] Spoofing de enumeração de fontes (`measureText`)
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
