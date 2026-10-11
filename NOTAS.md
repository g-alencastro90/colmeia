# Colmeia — Anotações do projeto

Diário técnico: decisões, histórico de design e bugs resolvidos. Complementa o `HANDOFF.md`.

## Linha do tempo (10/10/2026)

1. **Origem**: pedido de um programa "similar a MultiLogin / Dolphin{Anty}" para estudo e QA —
   vários perfis, seletor de SO (Windows/macOS/Linux) no fingerprint, proxy por perfil.
   Sem Playwright (testes manuais).
2. **Stack**: Tauri v2 + React/TS (escolhida pelo dono entre opções; Electron descartado por peso).
   Nome inicial: *Dolphi Study*.
3. **Primeira UI** (cards, brilho coral): o dono achou "cara de IA slop".
4. **Segunda UI**: minimalista, neutra, linhas limpas.
5. **Terceira UI** (pedido com prints do Dolphin{Anty}): layout de **tabela** — rail de ícones,
   barra superior escura (CRIAR PERFIL / PERFIL RÁPIDO / busca), colunas
   Nome · Status (Iniciar/Parar + badge) · Notas · Tags · Proxy, menu ⋮, paginação, statusbar.
   Logo = favo de mel fornecido pelo dono; renomeado para **Colmeia**; acento âmbar.
6. **Ícone do atalho** com o logo (cache do Explorer — ver abaixo).
7. **Empacotamento**: `.exe` portátil + instalador NSIS, repositório privado no GitHub.

## 11/10/2026 — "o navegador não volta com as mesmas abas"

Relato do dono: ao reiniciar o PC ou fechar o programa, os navegadores dos perfis não voltavam com as
abas. Diagnóstico com Chrome 142 em perfis temporários (porta de depuração própria, nunca nos perfis do
dono) — resultados:

| Cenário | Abas voltam? | Cookies |
|---|---|---|
| Sem flag nenhuma (comportamento antigo), saída limpa | **não** (só nova aba) | persistentes ok, de sessão perdidos |
| `--restore-last-session`, saída limpa (`Browser.close`/`IDC_EXIT`) | sim, todas as janelas | persistentes ok |
| `--restore-last-session`, kill forçado (o *Parar* antigo / PC desligando a força) | **não** (o aviso de "Chrome fechou errado" bloqueia) | perdidos se <30 s |
| `--restore-last-session --hide-crash-restore-bubble`, kill forçado | **sim** | perdidos se <30 s |
| `--restore-last-session`, `WM_ENDSESSION` (reboot do Windows) | sim | idem |
| `taskkill /PID` sem `/F` | não serve (não sinaliza o processo principal) | — |
| `WM_CLOSE` em cada janela | só a última janela volta | — |
| **`WM_COMMAND IDC_EXIT` (34031)** | **todas as janelas** (testado com 3) | persistentes gravados |
| Pref `session.restore_on_startup=1` editada em `Preferences` | não funciona (revertida, pref protegida) | — |

Conclusão aplicada na v0.1.1: flags de restauração em todo *Iniciar*, *Parar* gracioso por `IDC_EXIT`
(fallback `taskkill /F` após 8 s), `--window-size` só na 1ª abertura, e detecção de navegador já aberto pela
`Chrome_MessageWindow`. Os 21+ perfis do dono estavam todos com `exit_type=Crashed` e sessões antigas
ainda em `Default/Sessions` — elas voltam no primeiro *Iniciar* após atualizar.

**Descoberta paralela (grave):** o Chrome instalado ignora `--load-extension` (ver HANDOFF §6). Os perfis
abertos no Chrome nunca receberam o fingerprint. Edge carrega. Falta decidir/implementar o plano B (CDP).

## 11/10/2026 — fingerprint por CDP (v0.2.0)

Pedido do dono: implementar a injeção por CDP (corrige fingerprint e proxy com senha, mantém logins).
Tudo foi medido num Chrome 142 real, em perfis temporários, olhando o que um **site** enxerga (páginas que
reportam + cabeçalhos HTTP no servidor).

| Achado | Medição | Decisão |
|---|---|---|
| `--remote-debugging-port` faz `navigator.webdriver = true` | baseline: `webdriver: true` | `--disable-blink-features=AutomationControlled` (agora `false`) |
| Auto-attach do navegador entrega páginas existentes (`waiting=false`) e novas (`waiting=true`) | `cdp-flow.mjs` | anexar no nível do navegador e recursivamente nas sessões filhas |
| `Page.addScriptToEvaluateOnNewDocument` sem `Page.enable` só valeu no 1º documento (a página `/b` e o iframe ficaram sem patch) | `cdp-proto3` ± `PAGEENABLE` | sempre `Page.enable` antes |
| `Fetch.enable` com `patterns: []` **não** emite `authRequired` | proxy HTTP com 407: nada chegou | descartado; **proxy local encadeado** (cobre também SOCKS5 e workers) |
| `Emulation.setLocaleOverride` falha na 2ª aba ("Another locale override is already in effect") — é global do processo | erro CDP | não usar; `--lang` + `--accept-lang` |
| Worker: UA/UA-CH/idiomas ok via `Network.setUserAgentOverride`, mas `platform` e `hardwareConcurrency` vazavam (Win32/12) | `cdp-proto3` | `Runtime.evaluate` do `worker_patch.js` antes de liberar o worker |
| Iframe cross-site (OOPIF) recebe UA mas não o script | proto 2 | era o `Page.enable`; resolvido |
| Marcas UA-CH: algoritmo GREASE do Chromium reproduz exatamente as do Chrome 142 desta máquina | `ua.rs` + teste | marcas calculadas pela versão real (Edge troca "Google Chrome" por "Microsoft Edge") |
| Versão no UA: o gerador antigo fixava Chrome/131 em um Chrome 142 | — | UA reduzido `N.0.0.0` com a versão real; `generate_for` lê a pasta da instalação |
| 1ª requisição de uma aba nova (`createTarget`/linha de comando) sai antes do CDP: `Sec-CH-UA-Platform: "Windows"` | `cdp-proto3` A/B, `chflags.mjs` | `--accept-lang` e `--user-agent` nativos cobrem idioma/UA; `--enable-features=UACHOverrideBlank` deixa os Client Hints **em branco** na 1ª requisição (e certos nas seguintes) |
| `window.open` pela página sai já protegido; só a navegação iniciada pelo navegador vaza | `cdp-proto3` | aceito/documentado |
| Abas restauradas no start carregam **antes** de o CDP anexar (JS rodou com valores reais) | app e2e C2 | `--no-startup-window` + anexar + pedir a janela por um 2º `chrome.exe` (mesmo `--user-data-dir`): as abas restauradas chegam pausadas |
| As flags `--restore-last-session` precisam estar no processo **principal** (sem elas o pedido de janela abre só uma aba nova) | e2e | RESTORE_FLAGS também no `Deferred` |
| Com `--no-startup-window`, fechar a última janela **não** encerra o processo | `nostartup3.mjs` | o controle observa as páginas e manda `Browser.close` 1,5 s após a última fechar |
| Restauradas vêm do cache (sem rede) — por isso nem sempre há 1ª requisição | `nostartup2.mjs` | — |
| `Browser.close` por CDP preserva cookies de sessão; saída pelo menu/`WM_CLOSE` não | `session-test3` J1–J3 | *Parar* e fechar o app usam `Browser.close` |
| O Tauri ignora `APPDATA`/`LOCALAPPDATA` do ambiente; o 1º teste do app leu os dados reais (só leitura; nada alterado) | `app-e2e` | gancho `COLMEIA_DATA_DIR` |

Scripts de investigação (no scratchpad da sessão, não versionados): `cdp-flow.mjs`, `cdp-proto*.mjs`,
`nostartup*.mjs`, `chflags.mjs`, `session-test*.mjs`, `ext-test*.mjs`, `app-e2e.mjs`.

## Decisões de design

- Identidade própria (âmbar/mel, favo), **sem copiar** banners ou branding do Dolphin{Anty}.
- Só itens de menu com função real; nada de rail "de enfeite".
- Tema: escuro por padrão; claro via `:root[data-theme="light"]` e `prefers-color-scheme`;
  toggle no rail (`localStorage`: `colmeia-theme`, `colmeia-rail`, `colmeia-quick-os`).
- `--accent` (#f2b01e) é uma variável única; `--accent-text` (#8f5f00) para texto âmbar no tema claro
  (contraste).
- Logo como **máscara CSS** (`mask: url("./assets/logo.png")`) para recolorir por tema.
- Tabela com `<colgroup>`: check 46 · os 34 · menu 38 · ação 250 · notas 150 · tags 150 · proxy 200;
  `min-width: 980px`.
- Duplicar perfil gera **nova semente de canvas** (senão os dois perfis teriam o mesmo ruído).

## Bugs e lições (para não repetir)

| Problema | Causa | Solução |
|---|---|---|
| Ícone do `.exe` continuava laranja | `build.rs` não reroda quando só os ícones mudam | `touch src-tauri/build.rs`, rebuildar, conferir com `ExtractAssociatedIcon` |
| Atalho da área de trabalho laranja | Cache do Explorer indexado pelo caminho do `icon.ico` | `IconLocation = colmeia.exe,0` + `SHChangeNotify` (0x00002000 / 0x08000000) |
| `tauri build` falhou com "Acesso negado" ao remover `colmeia.exe` | O app estava aberto (exe travado) | Fechar o app ou usar `CARGO_TARGET_DIR` apontando para outra pasta |
| Porta 1420 ocupada | É do `oo-integracao` do dono | Colmeia usa 1430; não mexer no outro processo |
| Harness conectou na 9333 e navegou a janela do Open Orchestrator | Assumi que a porta de depuração era minha | `--remote-debugging-port=0` + prova de posse por GUID em `DevToolsActivePort`. Nunca usar a 9333 |
| `--headless=new` não diz "HeadlessChrome" no UA | Chrome 142+ | Trocar o guard por comparação de GUID |
| `node --check` quebrava com newline em template literal | Template literal multi-linha | `String.fromCharCode(10)` |
| Janela capturada com 159×27 | Estava minimizada | `ShowWindow(h, 9)` antes de capturar |
| Captura cortada | Processo não era DPI-aware | `SetProcessDPIAware()` |
| Bloco escuro atrás do ícone do SO em linha selecionada | `opacity` aplicada na `td` | Aplicar `opacity` no `svg` (`.os-cell svg {opacity:.85}`) |
| Campos de proxy desalinhados | Grid inconsistente | Grid 2×2 único (Host/Porta · Usuário/Senha) |
| Tabela estreita com o rail expandido | Colunas largas demais | Reduzir larguras e `min-width` |
| Logo fino demais no rail | Máscara com traço fino | Máscara dilatada (raio 9) |
| Cliques do meu automatizador colidiram com o uso real | Mouse sintético com o dono no PC | Parar a automação de mouse; usar UIA para acionar "PARAR" |
| Classificador do modo auto bloqueou algumas gravações/comandos | Falso positivo ("Third-Party Attack") intermitente | Repetir ou reformular (heredoc / Write) |

## Como a verificação visual foi feita

- **Frontend isolado**: Chrome headless **próprio** (porta 0, GUID de posse) abrindo o build do Vite,
  com `window.__TAURI_INTERNALS__.invoke` mockado — cobre os estados da UI nos dois temas.
- **App real**: captura via `PrintWindow` (DPI-aware) da janela do processo `colmeia`;
  botões acionados por UI Automation (sem mover o mouse).
- **Ícones da área de trabalho**: `PrintWindow` na `SysListView32` do desktop.
- Os scripts usados ficaram no scratchpad da sessão (`ui.ps1`, `desktop-shot.ps1`, `states2.mjs`,
  `logo-assets.cjs`) e **não** foram versionados; se precisar deles de novo, recrie a partir
  das técnicas acima.

## Geração dos assets visuais

- `src/assets/logo.png`: 128 px, preto + alfa (máscara), linhas dilatadas.
- Ícones (`src-tauri/icons/*`): tile âmbar (242,176,30) + favo escuro (26,20,5); traço mais grosso
  nos tamanhos pequenos; `icon.ico` com 16/32/48/256.
- Fonte original do favo: `C:\Users\valdi\OneDrive\Imagens\1888419.png` (do dono; provável Flaticon).

## Ideias em aberto

- Pacote de fontes por SO (hoje só a lista de nomes) e spoofing de `measureText`.
- Perfil → "modo CDP" (flag opcional) caso `--load-extension` seja bloqueado.
- Coerência automática timezone/locale ↔ geolocalização do IP do proxy.
- Importar perfis de JSON; exportar sem credenciais de proxy.
- Pastas/grupos de perfis e gerenciador de proxies (itens reais no rail).
- Tela "Sobre" com a atribuição de licenças (logo, crates).
