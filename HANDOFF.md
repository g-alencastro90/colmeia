# Colmeia — Handoff

> Documento para retomar o projeto em outra sessão sem depender de memória de conversa.
> Última atualização: 11/10/2026 · versão do app: **0.2.0** (fingerprint por CDP, proxy local, sessão preservada)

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
| Fingerprint | **CDP** (Chrome DevTools Protocol), não extensão | O Google Chrome **ignora `--load-extension`** (verificado no Chrome 142; Edge ainda carrega). A v0.1 usava extensão e, portanto, nunca aplicou o fingerprint no Chrome. |
| Proxy com senha | **Proxy local encadeado** (Rust/tokio) | Chrome não autentica SOCKS5 e, sem extensão, não entrega usuário/senha de proxy HTTP. |
| Persistência | `profiles.json` em `%APPDATA%/com.study.dolphi` | Simples. O `identifier` `com.study.dolphi` foi **mantido de propósito** (nome antigo "Dolphi Study"); trocar perderia os perfis existentes. |
| Porta de dev | **1430** | A 1420 é de outro projeto do dono (oo-integracao). |

## 3. Como funciona (v0.2.0)

**Pasta por perfil**: `<app_data>/profiles/<id>/user-data` → `--user-data-dir` (cookies, storage, cache e
histórico separados).

**Abertura (`open_browser` em `lib.rs`)** — a ordem importa:
1. Sobe o **proxy local** (`proxy.rs`) se o proxy do perfil tem usuário/senha.
2. Abre o navegador **sem janela** (`launcher::Mode::Deferred`: `--no-startup-window`) com as flags nativas:
   `--remote-debugging-port=0`, `--disable-blink-features=AutomationControlled` (senão o Chrome marca
   `navigator.webdriver = true` ao ter porta de depuração), `--user-agent`, `--accept-lang`, `--lang`,
   `--enable-features=UACHOverrideBlank`, `--restore-last-session --hide-crash-restore-bubble`, `TZ`, proxy,
   `--force-webrtc-ip-handling-policy=disable_non_proxied_udp` (só com proxy).
3. Uma thread (`cdp.rs::Controller`) lê `DevToolsActivePort`, conecta o WebSocket e liga
   `Target.setAutoAttach` com `waitForDebuggerOnStart`. Cada aba/iframe/worker nasce **pausado**.
4. **Só então** pede a janela: um segundo `chrome.exe` com o mesmo `--user-data-dir` entrega o pedido ao
   navegador aberto (`Mode::Window{restore:true}`), que restaura a sessão anterior. Resultado: **nenhuma aba,
   nem as restauradas, executa antes do fingerprint** (testado: todas as cargas já saem protegidas).

**O que é aplicado a cada alvo anexado (`cdp.rs::configure_target`)**
- `Emulation.setUserAgentOverride` com `userAgentMetadata`: UA, plataforma, idiomas e **Client Hints nativos**
  (cabeçalhos HTTP `Sec-CH-UA*` incluídos, não só a API JS). Versão e marcas vêm do **navegador real**
  (`Browser.getVersion`); a marca GREASE/ordem seguem o algoritmo do Chromium (`ua.rs`, validado contra o
  Chrome 142 desta máquina).
- `Emulation.setTimezoneOverride`, `setHardwareConcurrencyOverride`.
- `Page.enable` + `Page.addScriptToEvaluateOnNewDocument` (`js/fp_inject.js`): memória, tela/DPR, WebGL
  vendor/renderer, ruído de canvas determinístico (cópia ruidosa em `toDataURL/toBlob/getImageData`;
  mesma semente = mesmo resultado, inclusive em iframes), tudo em getters no *prototype* e com
  `Function.prototype.toString` mascarado ("[native code]", sem `prototype` próprio).
  **`Page.enable` é obrigatório**: sem ele o script só roda no 1º documento.
- Workers: `Network.setUserAgentOverride` + `Runtime.evaluate` de `js/worker_patch.js` (plataforma, CPU, memória).
- Iframes de outro site (processo separado) e workers chegam como alvos filhos (auto-attach recursivo).

**Parar** (`stop_browser`): `Browser.close` por CDP — fecha tudo guardando abas, janelas e até **cookies de
sessão** (é o único caminho que os preservou nos testes). Sem controle conectado: comando "Sair" do Chrome
(`WM_COMMAND IDC_EXIT` 34031 nas janelas) e, por último, `taskkill /F` após 8 s.

**Fechar a última janela** encerra o navegador (`exit_when_empty`): o processo aberto sem janela inicial,
diferente do Chrome normal, ficaria vivo em segundo plano.

**Fechar o Colmeia** fecha todos os navegadores em paralelo (como o Parar), grava `last_session.json` com os
perfis que estavam abertos e, na próxima abertura, a UI oferece "Reabrir os N perfis" (um de cada vez). O
fingerprint só vale com o app conectado, por isso os navegadores não ficam soltos.

**Navegador já aberto** (app reaberto, ou aberto por versão antiga) é achado sem varrer processos: o Chrome
cria uma janela `Chrome_MessageWindow` (message-only) cujo **título é o caminho do `--user-data-dir`**
(`winproc::instance_pid`). Se a porta de depuração ainda existe, o controle reconecta; senão o perfil aparece
**sem proteção** (ícone do SO em vermelho na tabela) e é preciso parar e iniciar de novo.

**Indicador na tabela**: ícone do sistema em **âmbar** = fingerprint ativo; **vermelho** = aberto sem proteção
há mais de 6 s.

## 4. Mapa do código

```
src-tauri/
  Cargo.toml            pacote `colmeia`, lib `colmeia_lib`; deps: tauri 2, tungstenite (WS síncrono), tokio (proxy), base64, serde, rand, uuid
  tauri.conf.json       productName "Colmeia", janela 1280x800 (mín. 1000x620), devUrl :1430
  src/lib.rs            estado `Running` (sessões), `open_browser`, comandos Tauri, fechamento do app
  src/launcher.rs       find_browser(), `launch` em 3 modos (Normal | Deferred | Window), flags
  src/cdp.rs            Controller (thread por navegador): conecta, anexa, aplica fingerprint, Browser.close
  src/ua.rs             versão real do navegador, UA reduzido, marcas GREASE, userAgentMetadata
  src/proxy.rs          proxy local encadeado: HTTP CONNECT/GET e SOCKS5 com usuário/senha
  src/winproc.rs        Win32: achar o navegador pelo --user-data-dir, esperar saída, IDC_EXIT/WM_CLOSE
  src/js/fp_inject.js   script de página (memória, tela, WebGL, canvas) — `__FP_JSON__` substituído
  src/js/worker_patch.js patch de workers
  src/profile.rs        Proxy / Fingerprint / Profile (`#[serde(default)]`), load_all/save_all
  src/fingerprint.rs    generate_for(os, versão instalada): pacote coerente por SO
  src/e2e_tests.rs      14 testes (ver §6b)
  icons/                tile âmbar + favo
src/
  App.tsx               estado, tema, polling (running_profiles → {id, protected}), diálogo "reabrir"
  views/ProfilesView.tsx  tabela (ícone do SO âmbar/vermelho = proteção)
  views/EditorView.tsx    criar/editar perfil
  components/, lib.ts, types.ts, icons.tsx, styles.css
releases/               executáveis versionados (ver §7)
```

**Comandos Tauri**: `list_profiles`, `generate_fingerprint(os)`, `save_profile`, `delete_profile`,
`launch_profile` (devolve o pid; se já aberto e há URL, abre a URL na instância existente),
`stop_profile` (async), `running_profiles` → `[{id, protected}]`, `open_profile_folder`, `last_session`,
`clear_last_session`.

**Ganchos de QA (variáveis de ambiente)**: `COLMEIA_DATA_DIR` (dados fora de `%APPDATA%`; o Tauri ignora
`APPDATA` do ambiente) e `COLMEIA_BROWSER_ARGS` (flags extras do navegador, ex.: `--window-position=-32000,-32000`
para abrir fora da tela).

## 5. Estado atual (v0.2.0)

Pronto e verificado (testes automatizados com Chrome 142 real + teste do app real com dados isolados):
- Fingerprint por SO via CDP: UA/UA-CH nativos (cabeçalhos e API), plataforma, idiomas, timezone, CPU, memória,
  tela, WebGL, canvas, workers, iframes de outro site, `navigator.webdriver = false`.
- Proxy HTTP e SOCKS5 **com usuário/senha** por proxy local; WebRTC impedido de vazar o IP real.
- Sessão preservada: abas, janelas e **cookies de sessão** voltam depois de Parar/fechar o Colmeia/reiniciar.
- Tabela de perfis (Iniciar/Parar, status, notas, tags, busca, filtros, menu ⋮, perfil rápido), editor, tema
  claro/escuro, diálogo de reabrir sessão anterior.

## 6. Limites conhecidos (honestos)

- **Porta de depuração local**: cada navegador de perfil abre `127.0.0.1:<porta aleatória>` e o app abre um
  proxy local quando o proxy tem senha. Qualquer programa **do próprio PC** poderia se conectar a eles
  (a depuração dá acesso total ao navegador, inclusive cookies). Não há exposição à rede. Decisão consciente.
- **1ª requisição de uma janela nova** sai antes de o CDP assumir: UA e idioma já vão nativos, e os Client Hints
  saem **em branco** (`UACHOverrideBlank`) em vez de revelar o sistema real. Da 2ª em diante, tudo do perfil.
- Injeção por JS/CDP não muda **TLS (JA3/JA4)** nem o render **real** da GPU (só Chromium modificado). A fonte
  das fontes (`measureText`), AudioContext e a lista de plugins ainda não são falsificados.
- **Encerramento forçado** (queda de energia, `taskkill /F`): as abas voltam (`--restore-last-session
  --hide-crash-restore-bubble`), mas o Chrome só grava a sessão em disco alguns segundos depois da última
  mudança (medido: com 8 s ainda se perde, com 20 s não) e os cookies a cada ~30 s.
- Navegadores abertos por uma **versão antiga** do app (sem porta de depuração) ficam sem proteção até serem
  parados e iniciados de novo.
- `canvas_noise_seed` é **u64** (o JS arredonda ao exibir; inofensivo). **Não trocar para u32** sem migrar: o
  `profiles.json` inteiro deixaria de carregar (lista vazia).
- O logo (`1888419.png`) provavelmente é um asset do Flaticon: a licença gratuita exige **atribuição** se o app
  for distribuído.
- O rail tem só "Perfis" de propósito (sem itens falsos de menu).
- Perfis criados no Chrome **não** devem ser abertos no Edge (cookies criptografados presos ao navegador).

## 6b. Testes

`cd src-tauri && cargo test -- --include-ignored --nocapture --test-threads=1 > log 2>&1` (~1 min) roda 6
unitários e **8 e2e** (`src/e2e_tests.rs`) com o Chrome/Edge instalado, em janelas fora da tela e perfis
temporários — nunca tocam nos perfis reais. Cada página de teste "reporta" o que enxerga e o servidor guarda os
cabeçalhos HTTP recebidos:
1. `fingerprint_via_cdp_chega_ao_site`: página, **worker**, **iframe de outro site**, cabeçalhos; nenhuma carga roda sem proteção.
2. `parar_via_cdp_preserva_aba_e_cookie_de_sessao`: aba protegida + cookie sem validade voltam.
3. `proxy_http_com_senha_via_proxy_local` (inclui HTTPS/CONNECT) e 4. `proxy_socks5_com_senha_via_proxy_local`.
5. `fechar_a_ultima_janela_encerra_o_navegador`.
6. `stop_fecha_com_sessao_preservada...`, 7. `kill_forcado_tambem_restaura_as_abas`, 8. controle negativo (sem a
   flag a aba **não** volta — prova que o teste distingue).

Teste do **app real** com dados isolados: `scratchpad/app-e2e.mjs` (`COLMEIA_DATA_DIR` + WebView2 por CDP):
diálogo de reabrir, indicador de proteção, site vendo MacIntel/Windows, Parar, fechar o app, reabrir.
Dicas: redirecione a saída para arquivo (um Chrome de teste herda o pipe de stdout e trava o terminal se
sobrar vivo; os testes têm `Guard`); **nunca** use a porta 9333 (Open Orchestrator).

## 7. Como rodar, buildar e publicar

```bash
npm install
npm run tauri dev                          # dev (porta 1430)
npm run tauri build -- --no-bundle         # só o .exe  -> src-tauri/target/release/colmeia.exe
npm run tauri build -- --bundles nsis      # instalador -> src-tauri/target/release/bundle/nsis/
```

- **Feche o app antes de rebuildar** (o `.exe` fica travado enquanto roda). Se não der para fechar, use
  `$env:CARGO_TARGET_DIR="C:\tmp\colmeia-target"` (build completo, alguns minutos).
- **Trocou ícones?** `touch src-tauri/build.rs` e rebuilde; senão o `.exe` mantém o ícone antigo.
- **Atalho na área de trabalho**: `IconLocation` deve ser `colmeia.exe,0`; depois de mudar, `SHChangeNotify`.
- Binários versionados em `releases/vX.Y.Z/` (**atual: `v0.2.0`**): `Colmeia_X.Y.Z_x64-setup.exe` (NSIS),
  `Colmeia_X.Y.Z_x64-portable.exe` e `SHA256SUMS.txt`. Requer WebView2 (já vem no Windows 11) e Chrome ou Edge.
  Sem assinatura de código: o SmartScreen pode avisar. Nova versão: subir `version` em `package.json`,
  `package-lock.json`, `tauri.conf.json` e `Cargo.toml`, buildar e copiar para `releases/vX.Y.Z/`.
- O repositório é **privado**; o `.gitignore` exclui `node_modules`, `dist` e `src-tauri/target`.

## 8. Armadilhas de ambiente (aprendidas na prática)

- **Nunca** conectar CDP a portas "conhecidas": a **9333** é do WebView2 do Open Orchestrator (já aconteceu de
  eu navegar a janela dele por engano). Use `--remote-debugging-port=0` e leia o `DevToolsActivePort` da **sua**
  pasta temporária.
- Não automatizar o mouse enquanto o dono usa o PC. Prefira UI Automation ou CDP do WebView.
- O dono tem **21+ perfis reais** com contas: testes **só** em perfis/pastas temporários.
- O Tauri resolve `app_data_dir` pela API de pastas do Windows (ignora `APPDATA` do ambiente) → use
  `COLMEIA_DATA_DIR` nos testes. O WebView2 do app fica em `%LOCALAPPDATA%\com.study.dolphi\EBWebView`.
- PowerShell 5.1 mutila aspas em `--jq` do `gh`: use `ConvertFrom-Json`. `gh` está fora do PATH das sessões
  antigas (ver memória do projeto).

## 9. Próximos passos (roadmap)

- [ ] Spoofing de enumeração de fontes (`measureText`) e AudioContext
- [ ] Locale/timezone configuráveis e coerentes com o IP do proxy (geolocalização do IP)
- [ ] Importar/exportar perfis
- [ ] Gerenciador de proxies e pastas no menu lateral
- [ ] Opção "ao fechar o Colmeia: manter navegadores abertos (sem proteção) / fechá-los" — hoje sempre fecha
- [ ] Atribuição do logo (ou trocar por arte própria) antes de qualquer distribuição pública
- [ ] Assinatura de código do `.exe` (hoje o SmartScreen pode avisar)

## 10. Para retomar rápido

1. `git clone` do repositório privado e `npm install`.
2. `npm run tauri dev` e abrir "Perfil rápido" para confirmar que tudo sobe.
3. Ler `NOTAS.md` (decisões e histórico de bugs) antes de mexer em UI, launcher ou CDP.
4. Antes de mudar `Profile`/`Fingerprint`, lembrar que `profiles.json` existente precisa continuar carregando
   (`#[serde(default)]` em campos novos).
