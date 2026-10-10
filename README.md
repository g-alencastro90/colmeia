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
   coerente: `navigator.platform`, User-Agent, Client Hints (UA-CH), resolução,
   `devicePixelRatio`, núcleos de CPU, memória, WebGL vendor/renderer e lista de
   fontes típicos daquele sistema.
3. **Injeção**: para cada perfil é gerada uma **extensão MV3** (em
   `.../profiles/<id>/ext`) que roda no mundo `MAIN` em `document_start`,
   sobrescrevendo os atributos **antes** de qualquer script da página.
4. **Timezone**: aplicado de forma nativa via variável de ambiente `TZ`.
5. **Proxy por perfil**: `--proxy-server` + a extensão resolve a autenticação
   HTTP (`onAuthRequired`). SOCKS5 só sem usuário/senha (limitação do Chrome).
6. **Iniciar/Parar**: o backend guarda o processo de cada navegador aberto;
   *Parar* encerra a árvore de processos. A lista consulta o estado a cada 1,5 s,
   então fechar a janela do navegador também atualiza o botão.

Os perfis ficam em `profiles.json` dentro do diretório de dados do app
(`%APPDATA%/com.study.dolphi`; o identificador interno foi mantido para não
perder perfis já criados).

## Limites honestos

- A injeção por JS engana checagens **em JavaScript**, mas **não** altera o
  fingerprint de **TLS (JA3/JA4)** nem o render **real** da GPU. Para isso só
  compilando um Chromium modificado.
- `--load-extension` pode exibir aviso do Chrome e o Google vem restringindo esse
  flag. Plano B: injetar via **CDP** (`--remote-debugging-port` +
  `Page.addScriptToEvaluateOnNewDocument`).
- Se o perfil já estiver aberto de uma sessão anterior do app, *Iniciar* abre
  outra janela na instância existente e o botão pode continuar como "Iniciar".

## Estrutura

```
src/
  App.tsx                  # estado, tema e ligação com o backend
  views/ProfilesView.tsx   # tabela de perfis
  views/EditorView.tsx     # criar/editar perfil
  components/              # Menu, InlineEdit, TopBar, Rail
  assets/logo.png          # máscara do favo (recolorida por CSS)
src-tauri/src/
  lib.rs                   # comandos Tauri (CRUD, iniciar/parar, pasta)
  profile.rs               # modelo + armazenamento JSON
  fingerprint.rs           # gerador coerente por SO
  launcher.rs              # spawn do Chrome + extensão MV3
```

## Roadmap

- [ ] Spoofing de enumeração de fontes (measureText)
- [ ] Injeção via CDP como alternativa à extensão
- [ ] Locale/timezone configuráveis e coerentes com o IP do proxy
- [ ] AudioContext e WebRTC (prevenção de vazamento de IP)
- [ ] Importação/exportação de perfis
- [ ] Gerenciador de proxies e pastas no menu lateral
