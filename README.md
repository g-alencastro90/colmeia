# Colmeia

Gerenciador de perfis de navegador **para estudo e testes de QA**. Cada perfil é um
Chromium isolado, com fingerprint coerente por sistema operacional
(Windows / macOS / Linux) e proxy próprio. Uso manual, sem automação.

Stack: **Tauri v2 (Rust)** + **React/TypeScript**. Leve (usa o WebView2 do Windows).

## Como rodar

```bash
npm install
npm run tauri dev                     # desenvolvimento (porta 1430)
npm run tauri build -- --no-bundle    # gera src-tauri/target/release/colmeia.exe
```

> O primeiro build baixa e compila muitas crates (vários minutos).
> Se trocar os ícones em `src-tauri/icons`, dê `touch` em `src-tauri/build.rs`
> antes do build; senão o ícone antigo continua embutido no `.exe`.

## O que tem

- **Lista de perfis** (tabela): iniciar/parar o navegador de cada perfil, status
  (Sem status / Ready / Em teste / Bloqueado), notas e tags editáveis na própria
  linha, proxy, seleção em massa, busca (atalho `/`), filtro por sistema, filtro
  por tag e paginação.
- **Menu da linha** (⋮): editar, duplicar (com semente de canvas nova), testar
  fingerprint no CreepJS, abrir a pasta do perfil e excluir (com confirmação).
- **Perfil rápido**: cria e abre na hora um perfil com o sistema escolhido.
- **Editor**: nome, status, tags, notas, sistema do fingerprint, proxy e a
  visualização de todos os valores gerados.
- Tema claro/escuro (segue o Windows; dá para alternar no menu lateral).

## Como funciona

1. **Isolamento**: cada perfil abre o Chrome/Edge com um `--user-data-dir` próprio
   (cookies, storage, cache e histórico separados).
2. **Fingerprint por SO**: ao escolher Windows/macOS/Linux, o app gera um pacote
   coerente (plataforma, User-Agent, Client Hints, resolução, DPR, CPU, memória,
   WebGL e idiomas típicos daquele sistema).
3. **Injeção por CDP**: o navegador abre sem janela, o Colmeia conecta na porta de
   depuração local e só então pede a janela. Cada aba, iframe e worker nasce pausado
   e recebe o fingerprint **antes** de qualquer script da página: UA e Client Hints
   nativos (cabeçalhos HTTP inclusive), timezone, CPU, e um script para memória,
   tela, WebGL e canvas (com ruído determinístico por perfil). *(O Google Chrome
   ignora `--load-extension`; por isso não usamos extensão.)*
4. **Proxy por perfil**: HTTP ou SOCKS5, **com usuário e senha**, por um proxy local
   que autentica no proxy remoto; o WebRTC é impedido de vazar o IP real.
5. **Sessão preservada**: *Parar* e fechar o Colmeia fecham o navegador por
   `Browser.close` (abas, janelas e até cookies de sessão ficam guardados); ao
   *Iniciar*, tudo volta de onde parou. Ao reabrir o Colmeia, ele oferece reabrir os
   perfis que estavam abertos.
6. **Indicador**: na tabela, o ícone do sistema fica âmbar quando o fingerprint está
   ativo naquele navegador e vermelho se ele estiver aberto sem proteção.

Os perfis ficam em `profiles.json` dentro do diretório de dados do app
(`%APPDATA%/com.study.dolphi`; o identificador interno foi mantido para não
perder perfis já criados).

## Limites honestos

- A injeção engana checagens **em JavaScript e nos cabeçalhos**, mas **não** altera o
  fingerprint de **TLS (JA3/JA4)** nem o render **real** da GPU. Para isso só
  compilando um Chromium modificado. Fontes (`measureText`) e AudioContext ainda
  não são falsificados.
- Cada navegador abre uma **porta de depuração em 127.0.0.1**: qualquer programa do
  próprio PC poderia se conectar a ela.
- A 1ª requisição de uma janela nova sai antes de o CDP assumir: UA e idioma já vão
  nativos e os Client Hints saem em branco (sem revelar o sistema real).
- Em encerramento forçado (queda de energia) as abas voltam, mas o que foi feito nos
  últimos ~10–30 s pode não voltar.
- Fechar o Colmeia fecha os navegadores (o fingerprint só vale com o app conectado).

## Estrutura

```
src/
  App.tsx                  # estado, tema, polling, diálogo de reabrir
  views/ProfilesView.tsx   # tabela de perfis
  views/EditorView.tsx     # criar/editar perfil
  components/              # Menu, InlineEdit, TopBar, Rail
  assets/logo.png          # máscara do favo (recolorida por CSS)
src-tauri/src/
  lib.rs                   # comandos Tauri, abrir/parar navegador, fechamento do app
  launcher.rs              # flags e modos de abertura do navegador
  cdp.rs                   # controle por CDP (aplica o fingerprint, Browser.close)
  ua.rs                    # versão real, User-Agent e Client Hints coerentes
  proxy.rs                 # proxy local encadeado (HTTP/SOCKS5 com senha)
  winproc.rs               # Win32: achar/fechar o navegador de um perfil
  js/                      # scripts injetados (página e workers)
  profile.rs, fingerprint.rs
  e2e_tests.rs             # testes com o Chrome real
```
## Roadmap

- [ ] Spoofing de enumeração de fontes (measureText)
- [ ] Locale/timezone configuráveis e coerentes com o IP do proxy
- [ ] AudioContext
- [ ] Importação/exportação de perfis
- [ ] Gerenciador de proxies e pastas no menu lateral
