> **Esta é a página do Mikado original**, de StarHelel, no commit `dec5bfc` (2026-12-09), guardada pelas descrições
> detalhadas: <https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled>. A página deste projeto está
> [aqui](../../README.md) (em inglês). O que muda nesta versão: a tela única é o padrão, a 30 FPS, e usa o jogo sem o update
> v1.2.0; a tradução e os pacotes de ícones são baixados em vez de incluídos; e o ícone do launcher não é a arte da ATLUS.

# Mikado — Shin Megami Tensei IV para PC

[English](README.mikado.md) | **Português (Brasil)**

> [!IMPORTANT]
> **Projeto feito quase inteiramente com IA** (Claude, via Claude Code), dirigido e testado por um humano. Compartilhado
> como está; use por sua conta.

**Mikado** é um port nativo para Windows de *Shin Megami Tensei IV* (Nintendo 3DS, EUA) feito por **recompilação
estática**: o código ARM do jogo é traduzido para C antes da execução ([3dsrecomp](https://github.com/fearkov/3dsrecomp))
e compilado para o seu PC, com o [Zakuro](https://github.com/fearkov/zakuro) reimplementando o sistema do 3DS (kernel,
serviços, GPU PICA200 → Vulkan, som). Não é um emulador interpretando o jogo. Ele parte do
[smt4-recomp](https://github.com/Invictus-potens/smt4-recomp), como o Monado partiu do LASRecomp.

> [!NOTE]
> **Nenhum arquivo do jogo está incluído.** Você precisa da sua própria cópia, legalmente obtida e já descriptografada.
> Instruções de como obter ou descriptografar o jogo **não** serão fornecidas. Tudo o que o build gera (`code/`, o
> programa, os pacotes de ícones) contém dados do jogo: **nunca publique nem compartilhe**.

## Regras de uso

- Somente a sua própria cópia: `.3ds`/`.cci` descriptografado de *Shin Megami Tensei IV* (EUA, `00040000000E5C00`),
  mais o update `.cia` (v1.2.0) e o DLC `.cia`, também descriptografados.
- **Nunca publique ou compartilhe**: o jogo em qualquer formato, chaves, arquivos extraídos, código gerado, saves,
  pacotes de textura/ícones feitos a partir do jogo, nem o pacote HD que o instalador baixou.
- Projeto de fãs, sem afiliação com Atlus, SEGA ou Nintendo. A licença MIT cobre só este código.
- As regras completas (a "constituição") estão em [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## O que este port acrescenta

| Recurso | Como |
|---|---|
| **Update v1.2.0 e todas as DLCs** | O código **do update** é o recompilado (detectado ao lado da ROM); as 17 DLCs são carregadas da mesma pasta. Os endereços dos overrides foram remapeados v1.0 → v1.2.0 e verificados (`tools/build/src/version.rs`). |
| **Texturas HD** | `tools/install_hd_pack.ps1` liga o pacote "SMT IV HD" (formato Citra) à pasta de mods, sem copiar. |
| **Ícones de Xbox / PlayStation** | `tools/padicons/make_icons.py` troca as letras A/B/X/Y/L/R dos prompts pelos símbolos do controle (Xbox: B/A/Y/X, LB/RB; PS: ○/×/△/□, L1/R1) a partir dos pacotes `.pak` que você baixou; escolhidos automaticamente pelo controle conectado. |
| **Resolução interna** | 720p, 1080p, 1440p e 4K, ou 1x a 9x a do 3DS. O 3DS só escala por números inteiros (400x240 × N): 720p, 1440p e 4K são exatos; 1080p renderiza 2000x1200 e reduz (supersampling). Com o widescreen 16:9: 1281x720, 2135x1200, 2562x1440, 3843x2160. |
| **NVIDIA DLSS 4 / 4.5** | Só GPUs RTX. Modos DLAA (100%), Qualidade (67%), Equilibrado (58%) e Desempenho (50%); modelo DLSS 4.5 (preset M) ou DLSS 4 (preset K). O jogo desenha a tela de cima numa fração da resolução da tela, com jitter, e o DLSS reconstrói em resolução nativa usando a profundidade e vetores de movimento por objeto. Com o DLSS ligado, a resolução interna é ignorada. As DLLs do Streamline vêm no port (`third_party\streamline\bin\x64`) e o instalador as copia para junto do jogo. |
| **Exit Game** | Parte das "Novas Implementações" (desligado nas opções sem elas). O jogo ganhou como sair dele, nos próprios menus: **Exit Game** abaixo de Add-On Content no menu título e um botão **Exit Game** à direita de Play Log no menu Burroughs (com a tradução PT-BR: **Sair do Jogo**), no mesmo estilo dos outros itens (o ícone é o de Save/Load com a seta para a direita). Veja `docs/EXIT.md`. |
| **Traduções** | Pasta `translations\` com traduções no formato do Luma3DS (ex.: a PT-BR). A aba **Traduções** do launcher escolhe e prepara a tradução: o `code.ips` dela, feito para o jogo sem update, é movido para o código do update v1.2.0 (os textos que ficam no código e as tabelas de ponteiros), e as texturas traduzidas são redesenhadas sobre o pacote HD (arte HD, texto traduzido ampliado, fontes letra por letra), com os ícones de Xbox / PS por cima. |
| **30 / 60 / 120 FPS + V-Sync** | O jogo continua a 30 e na velocidade normal; 60 e 120 desenham 1 ou 3 quadros intermediários (interpolação geométrica do Zakuro, generalizada para 3 fases). V-Sync liga/desliga. Com V-Sync ligado, 120 exige monitor de 120 Hz+ (num de 60 Hz o port mostra 60 e avisa); com V-Sync desligado funciona em qualquer monitor. |
| **Tela dupla adaptada ao PC** | Novo layout **Overlay** (padrão): a tela de cima ocupa a janela e a de baixo fica num canto, com tamanho (15–100 %) e posição ajustáveis; **F7** ou **L3** escondem/mostram. Também: tela grande + pequena ao lado (tamanho/posição ajustáveis), lado a lado, empilhadas, só uma tela. **F9** troca de layout. |

Pesquisa por trás dos layouts: os emuladores de tela dupla (Citra/Azahar "Large Screen" com proporção ajustável,
melonDS "Hybrid", troca rápida de telas) mostram que, num monitor 16:9, empilhar as telas desperdiça quase metade da
área. Em SMT IV a tela de baixo mostra o mapa e menus de toque, então ela fica visível por padrão num canto, sem
roubar espaço da de cima, e some com um botão.

## Instalação

Precisa de: Windows 10/11 64-bit, uma GPU com Vulkan, ~12 GB livres, 8 GB de RAM e internet na primeira vez.

1. **Extraia o zip do port** numa pasta sua, por exemplo `C:\Jogos\Mikado`. Evite pastas sincronizadas (OneDrive) e
   `Arquivos de Programas`.
2. **Coloque o jogo numa pasta**: a ROM `.3ds` descriptografada e, na mesma pasta, o update v1.2.0 `.cia` e o DLC
   `.cia` (também descriptografados; o update é recomendado, o DLC é opcional).
   **Vozes em japonês:** a ROM com o patch de *undub* funciona do mesmo jeito (é a ROM com que o port foi testado).
3. **Abra `SMTIV_PC.exe`** (dois cliques). Na primeira vez ele abre direto na aba **Instalação**:
   1. **O que instalar**: escolha uma das 9 opções (abaixo).
   2. **O jogo**: clique em **Escolher ROM...**; ele confere se é a ROM certa e descriptografada e se o update e o DLC
      estão na pasta.
   3. **Verificação do PC**: ele confere o que a opção precisa (Rust, o compilador C do MSYS2, Git, Python, Vulkan,
      `winget`, `curl`/`tar` do Windows, a placa NVIDIA RTX para o DLSS) e marca o que já está ok e o que será
      instalado.
   4. **Instalar**: instala o que falta pelo `winget`, baixa as texturas HD, compila o jogo (20 a 40 minutos na
      primeira vez, com barra de progresso) e prepara as partes escolhidas. Se algo der errado, ele diz o que fazer e
      abre o log. O Windows pode pedir permissão.
4. Pronto: o botão **JOGAR** inicia o jogo. Nas próximas vezes, abra o `SMTIV_PC.exe` de novo. No jogo, **Esc** abre o
   menu do Zakuro. Para trocar de opção depois, volte à aba **Instalação** e instale de novo (só o que falta é feito).

| Opção | Jogo base + update + DLCs | Texturas HD | Tradução PT-BR | NVIDIA DLSS | Ícones novos + Exit Game |
|---|:-:|:-:|:-:|:-:|:-:|
| 1. Apenas o jogo | ✔ | | | | |
| 2. Jogo + Texturas HD | ✔ | ✔ | | | |
| 3. Jogo + Tradução | ✔ | | ✔ | | |
| 4. Jogo + Texturas HD + Tradução | ✔ | ✔ | ✔ | | |
| 5. Jogo + DLSS | ✔ | | | ✔ | |
| 6. Jogo + Texturas HD + DLSS | ✔ | ✔ | | ✔ | |
| 7. Jogo + Novas Implementações | ✔ | | | | ✔ |
| 8. Jogo + Texturas HD + Novas Implementações | ✔ | ✔ | | | ✔ |
| 9. Tudo | ✔ | ✔ | ✔ | ✔ | ✔ |

O que vem no port e o que é baixado:

- **Incluídos no zip**: a tradução PT-BR v1.0 da **Equipe Amala** (`translations\Shin Megami Tensei IV PT-BR v1.0`,
  com os créditos completos em `Leia isso.txt`), as DLLs do **NVIDIA DLSS** (Streamline SDK 2.14.16, em
  `third_party\streamline\bin\x64`, com as licenças da NVIDIA) e os pacotes de ícones Xbox / PlayStation
  (`tools\padicons\packs`).
- **Baixado pelo instalador**: o pacote de texturas **SMT IV HD 1.3** (652 MB, Google Drive), as ferramentas de build
  (pelo `winget`) e o recompilador [3dsrecomp](https://github.com/fearkov/3dsrecomp).
- O DLSS só funciona em placas NVIDIA RTX; em outras placas o instalador avisa e o jogo usa a resolução interna.
- `SMTIV_PC.exe --install <1-9>` instala direto com a opção do número.

### Instalação manual (avançado)

O que o instalador faz, para quem prefere a linha de comando: [Rust](https://rustup.rs) com a toolchain
`stable-x86_64-pc-windows-gnu`, o GCC do MinGW-w64 (MSYS2 `mingw-w64-ucrt-x86_64-gcc`, em `C:\msys64\ucrt64\bin`), git
e Python 3; então, nesta pasta:

```
cargo build-game "C:\caminho\Shin Megami Tensei IV.3ds"
cargo build --release --manifest-path launcher\Cargo.toml
```

`Build Mikado.bat` faz o mesmo e copia o `SMTIV_PC.exe` para esta pasta. O pacote HD também pode ser ligado com
`powershell -ExecutionPolicy Bypass -File tools\install_hd_pack.ps1 -Pack "C:\caminho\SMT IV HD 1.3"`, e os ícones
gerados com `python -I tools\padicons\make_icons.py "<rom.3ds>" "<pasta do pacote HD ou ->"
tools\padicons\packs\Xbox_UI.pak tools\padicons\packs\PS4_UI.pak mods\00040000000E5C00\icons`.

## Launcher

O `SMTIV_PC.exe` (código em `launcher\`) é o instalador e o launcher, no mesmo formato do launcher do Monado
(Xenoblade), em português, inglês ou espanhol:

| Aba | O que tem |
|---|---|
| **Gráficos** | ajuste rápido (Mais FPS = 720p / Equilibrado = 1080p / Mais qualidade = 4K), tela cheia, tamanho da janela (automático, 720p, 1080p, 1440p, 4K), resolução interna (720p = 3x 1200x720, 1080p = 5x 2000x1200, 1440p = 6x 2400x1440, 4K = 9x 3600x2160, ou multiplicador de 1x a 9x), filtro, formato da tela de cima (5:3 / 16:9 / 21:9, que liga o código de widescreen), **upscaler NVIDIA DLSS** (modo, modelo, aviso de DLLs faltando com botão para copiá-las, e se a GPU é suportada), disposição das telas e tamanho/posição da tela de baixo, FPS 30/60/120, V-Sync, FPS na barra de título; avançado: GPU, pacotes de texturas, Vulkan/OpenGL e **Pré-compilar shaders** |
| **Controles** | ícones dos botões (automático / Xbox / PlayStation / 3DS), controle conectado, teclas e botões do controle de cada botão do 3DS (clique e aperte), restaurar padrões. **Os ícones dos prompts seguem as atribuições**: com o X do 3DS no botão de baixo, o prompt X mostra A (Xbox) / × (PS); o launcher refaz os ícones ao salvar ou jogar |
| **Áudio e idioma** | volume, sem som, idioma do sistema do 3DS, idioma do launcher |
| **Traduções** | as traduções em `translations\`, qual usar (ou nenhuma), instalar (copiar uma pasta), preparar (também automático no JOGAR), créditos da tradução |
| **Mods** | pacotes de textura (ligar/desligar), instalar pacote HD, gerar os ícones Xbox/PS a partir dos `.pak`, melhorias e cheats (multiplicadores, Easy Recruit, alinhamento...) |
| **Instalação** | as 9 opções de instalação, a ROM, a verificação do PC, a instalação com progresso e log, e os créditos e licenças |

**JOGAR** salva os ajustes e, quando há variantes de shader novas, primeiro as pré-compila (barra de progresso, com
**Pular**). O jogo grava as variantes que encontra (estado do PICA200, sem dados do jogo) em
`cache\zakuro\pipelines\00040000000E5C00.seed`; `mikado.exe <rom> --precompile` as compila no cache do Vulkan. Também:
**Salvar ajustes**, **Valores padrão**, **Criar relatório** (logs + configurações em `reports\`, sem saves) e **Sair**.

## Onde ficam os dados

Tudo fica dentro da pasta do projeto (instalação portátil, marcada pelo arquivo `.mikado`), nada em `%APPDATA%`:

| Pasta | Conteúdo |
|---|---|
| `config\settings.toml` | configurações (FPS, V-Sync, resolução, layout, ícones, controles) |
| `save\` | saves do jogo (`save\user\savedata`), save states, cheats, logs |
| `mods\00040000000E5C00\` | pacote HD (`textures\hd`, baixado pelo instalador ou uma junção para a pasta do pacote) e ícones (`icons\xbox`, `icons\playstation`) |
| `cache\` | shaders compilados |

Para fazer backup dos saves, copie a pasta `save`. Nenhuma dessas pastas vai para o repositório (`.gitignore`).

## Controles

Xbox, PlayStation e outros controles funcionam (mapeamento posicional: o A do 3DS é o botão da direita). Teclado:
A/B/X/Y = X/Z/S/A, L/R = Q/W, Start/Select = Enter/Backspace, direcional = setas, Circle Pad = I/J/K/L, toque = mouse.
F7/L3 tela de baixo, F9 layout, F10 troca de tela, F11 tela cheia, F5/F8 salvar/carregar estado, Tab acelerar.

## Estado

Veja [`docs/dev/HANDOFF.md`](../dev/HANDOFF.md) para o que foi verificado no jogo e o que não foi.

## Créditos e licença

- **Shin Megami Tensei IV** © ATLUS / SEGA. *Shin Megami Tensei* é marca da Atlus. O ícone do `SMTIV_PC.exe` é a arte
  oficial de *Shin Megami Tensei IV* © ATLUS. Projeto de fãs, sem relação com Atlus, SEGA, Nintendo ou NVIDIA.
- **Port**: smt4-recomp (felip / Invictus-potens, MIT), Zakuro e 3dsrecomp (fearkov).
- **NVIDIA DLSS**: este programa usa o NVIDIA DLSS SDK e o NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation. NVIDIA,
  RTX e DLSS são marcas da NVIDIA Corporation. Licenças em `third_party\streamline` (`license.txt`,
  `3rd-party-licenses.md`, `bin\x64\nvngx_dlss.license.txt`).
- **Tradução PT-BR v1.0**: **Equipe Amala**. Líder do projeto: Zeros7. Tradução: AceDefective, alliekya, Castaway,
  flancatto, Guin, Haikiryu, Silver, Syn, Tequila Sunset, Vic, xtremegat. Revisão: deuce, ElevenWAV Violeta, Hyan,
  JackieDesgrace, Nicki Wazolski, Nova, Verhalt, zix65. Edição de imagens e vídeo: ElevenWAV Violeta, Zeros7. Testes,
  colaboradores e o Discord da equipe: `Leia isso.txt`, na pasta da tradução.
- **Texturas HD**: pacote SMT IV HD 1.3 (formato Citra / Azahar), dos seus autores.
- **Ícones Xbox / PlayStation**: pacotes Xbox_UI.pak e PS4_UI.pak do GameBanana, dos seus autores.
- **Vulkan headers**: Khronos (Apache-2.0 / MIT).

Créditos completos de todo conteúdo de terceiros em [`CREDITS.md`](../../CREDITS.md) (em inglês); as fontes e licenças, em [`NOTICE.md`](../../NOTICE.md); mudanças em arquivos de terceiros, em
[`docs/UPSTREAM.md`](../UPSTREAM.md). Licença MIT ([`LICENSE`](../../LICENSE)) para o código deste projeto.
