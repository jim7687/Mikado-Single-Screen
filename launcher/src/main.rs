//! [MIKADO] T090: the Mikado launcher, modelled on Monado's (Xenoblade): it edits config/settings.toml, the file the
//! game reads (graphics, controls, audio / language), manages the mods (texture packs, button icons, cheats),
//! precompiles the shaders of earlier runs (mikado.exe --precompile) and starts the game. Everything stays in the
//! project folder (the one holding `.mikado`). It holds no game code or data.
//!
//! [MIKADO] T153: SMTIV_PC.exe, at the top of the port's folder, is also its installer (the Install tab): it checks
//! the PC, installs the tools the build needs with winget, downloads the HD textures, builds the game and sets up the
//! parts picked (HD textures, the PT-BR translation, DLSS, the new icons and Exit Game).
//!
//! `--shot <file.png> <tab>` renders a tab (0-5) to a PNG and quits (for checking the layout). `--install <1-9>`
//! starts the installer with that choice.
//! `--update` puts in the newest version of the port, `--finish-update` builds the game after one (update.rs).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText};

const TITLE_ID: &str = "00040000000E5C00";
const ACCENT: Color32 = Color32::from_rgb(140, 217, 255);
const WARN: Color32 = Color32::from_rgb(255, 190, 80);
const BAD: Color32 = Color32::from_rgb(240, 100, 100);

#[path = "../../tools/build/src/sha256.rs"]
mod sha256;
mod update;

fn main() -> eframe::Result {
    let shot = shot_args();
    // the game's own icon, once the player has picked their copy
    let icon = saved_rom(&root()).and_then(|rom| game_icon(&rom)).or_else(|| eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SMTIV_PC")
            // --shot: taller, to see a whole tab
            .with_inner_size([1000.0, if shot.is_some() { 1500.0 } else { 720.0 }])
            .with_min_inner_size([760.0, 560.0])
            .with_visible(shot.is_none())
            .with_icon(icon.unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native("SMTIV_PC", options, Box::new(move |cc| Ok(Box::new(Launcher::new(&cc.egui_ctx, shot)))))
}

/// `--shot <file.png> <tab>`
fn shot_args() -> Option<(PathBuf, usize)> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--shot")?;
    Some((PathBuf::from(args.get(at + 1)?), args.get(at + 2).and_then(|t| t.parse().ok()).unwrap_or(0)))
}

// ------------------------------------------------------------------------------------------------ paths

/// the project folder: the one holding `.mikado`, from the launcher upwards, else the working directory
fn root() -> PathBuf {
    let exe = std::env::current_exe().ok();
    exe.as_deref()
        .and_then(Path::parent)
        .and_then(|dir| dir.ancestors().find(|d| d.join(".mikado").is_file()).map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// the launcher's own settings: the player's copy of the game, the language, the install choice
fn launcher_settings(root: &Path) -> Option<toml::Table> {
    std::fs::read_to_string(root.join("config").join("launcher.toml")).ok()?.parse().ok()
}

/// the player's copy of the game, as picked before
fn saved_rom(root: &Path) -> Option<PathBuf> {
    launcher_settings(root)
        .and_then(|t| Some(PathBuf::from(t.get("rom")?.as_str()?)))
        .or_else(|| std::fs::read_to_string(root.join("rom_path.txt")).ok().map(|t| PathBuf::from(t.trim())))
        .filter(|p| p.is_file())
}

// ------------------------------------------------------------------------------------------------ language

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Pt,
    En,
    Es,
}

/// the launcher's text: the Portuguese is the key, English and Spanish beside it
/// [MIKADO] T153: the credits, in the Install tab (NVIDIA's DLSS SDK license asks for its attribution in the credits)
const CREDITS: [&str; 8] = [
    "Shin Megami Tensei IV © ATLUS / SEGA. Nada do jogo vem com este programa: o ícone da janela é o da sua cópia. Projeto de fãs, sem relação com Atlus, SEGA, Nintendo ou NVIDIA.",
    "Mikado: StarHelel (github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled). Esta versão acrescenta a tela única.",
    "Port: recompilação estática com o 3dsrecomp e o runtime Zakuro (fearkov), a partir do smt4-recomp (Invictus-potens).",
    "Uso de IA: quase todo o código do Mikado e desta versão foi escrito com IA (Claude, pelo Claude Code), dirigido e testado por pessoas. Nenhuma arte, texto ou som do jogo foi gerado com IA para este projeto.",
    "NVIDIA DLSS: este programa usa o NVIDIA DLSS SDK e o NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation. NVIDIA, RTX e DLSS são marcas da NVIDIA Corporation. Licenças em third_party\\streamline.",
    "Tradução PT-BR v1.0: Equipe Amala (líder do projeto: Zeros7), com as equipes de tradução, revisão, edição e testes; créditos completos em \"Leia isso.txt\", na pasta da tradução.",
    "Texturas HD: pacote SMT IV HD 1.3 (formato Citra / Azahar), dos seus autores; baixado pelo instalador.",
    "Ícones de Xbox / PlayStation: pacotes Xbox_UI.pak e PS4_UI.pak do GameBanana, dos seus autores; baixados pelo instalador.",
];

/// with the game's update both screens show (zakuro's lib.rs, in_force)
const NO_SINGLE_SCREEN: &str =
    "Update v1.2.0 encontrado: com ele o jogo mostra as duas telas, como no Mikado original. Para a tela única, tire o .cia dele da pasta da ROM.";
const BAD_DOWNLOAD: &str = "O arquivo baixado não é o esperado: confira a internet e instale de novo.";
const NO_DOWNLOAD: &str = "O download falhou: confira a internet e instale de novo.";
const BY_HAND: &str = "O SETUP.md diz como pôr os arquivos à mão.";

const TEXT: &[(&str, &str, &str)] = &[
    (NO_SINGLE_SCREEN,
     "Update v1.2.0 found: with it the game shows both screens, as in the original Mikado. For the single screen, take its .cia out of the ROM's folder.",
     "Actualización v1.2.0 encontrada: con ella el juego muestra las dos pantallas, como en el Mikado original. Para la pantalla única, saca su .cia de la carpeta de la ROM."),
    (NO_DOWNLOAD, "The download failed: check the internet and install again.", "La descarga falló: revisa internet e instala de nuevo."),
    (BY_HAND, "SETUP.md says how to put the files in place by hand.", "SETUP.md dice cómo poner los archivos a mano."),
    (BAD_DOWNLOAD, "The downloaded file isn't the expected one: check the internet and install again.", "El archivo descargado no es el esperado: revisa internet e instala de nuevo."),
    ("Gráficos", "Graphics", "Gráficos"),
    ("Controles", "Controls", "Controles"),
    ("Áudio e idioma", "Audio and language", "Audio e idioma"),
    ("Mods", "Mods", "Mods"),
    ("Recompilação nativa para PC · configurações", "Native PC recompilation · settings", "Recompilación nativa para PC · configuración"),
    ("Idioma do launcher", "Launcher language", "Idioma del launcher"),
    ("Ajuste rápido", "Quick setup", "Ajuste rápido"),
    ("Mais FPS", "More FPS", "Más FPS"),
    ("Equilibrado (recomendado)", "Balanced (recommended)", "Equilibrado (recomendado)"),
    ("Mais qualidade", "More quality", "Más calidad"),
    ("Imagem", "Image", "Imagen"),
    ("Tela cheia", "Full screen", "Pantalla completa"),
    ("Tamanho da janela", "Window size", "Tamaño de la ventana"),
    ("Resolução interna", "Internal resolution", "Resolución interna"),
    ("O 3DS desenha a tela de cima em 400x240. Mais resolução: imagem mais nítida e mais carga para a GPU.",
     "The 3DS draws its top screen at 400x240. More resolution: a sharper image and more GPU load.",
     "La 3DS dibuja la pantalla superior a 400x240. Más resolución: imagen más nítida y más carga para la GPU."),
    ("Filtro", "Filter", "Filtro"),
    ("Suave", "Smooth", "Suave"),
    ("Nítido", "Sharp", "Nítido"),
    ("Pixels", "Pixels", "Píxeles"),
    ("Formato da tela de cima", "Top screen shape", "Formato de la pantalla superior"),
    ("5:3 (original do 3DS)", "5:3 (the 3DS's own)", "5:3 (original de la 3DS)"),
    ("16:9 (widescreen, mais visão nas laterais)", "16:9 (widescreen, more view at the sides)", "16:9 (panorámico, más vista a los lados)"),
    ("21:9 (ultrawide)", "21:9 (ultrawide)", "21:9 (ultrapanorámico)"),
    ("Widescreen: o jogo desenha a cena 3D mais larga (código de widescreen nas melhorias), sem esticar.",
     "Widescreen: the game draws a wider 3D scene (the widescreen code in the enhancements), not stretched.",
     "Panorámico: el juego dibuja la escena 3D más ancha (código panorámico en las mejoras), sin estirar."),
    ("Telas", "Screens", "Pantallas"),
    ("Disposição das telas", "Screen layout", "Disposición de las pantallas"),
    ("Tela de cima + de baixo num canto (PC)", "Top screen + bottom one in a corner (PC)", "Pantalla superior + inferior en una esquina (PC)"),
    ("Troca sozinha entre o minimapa, a batalha e os menus", "Switch by itself between the minimap, battles and menus", "Cambia sola entre el minimapa, la batalla y los menús"),
    ("Tamanho da tela de baixo inteira (batalhas, Burroughs, escolhas)", "Whole bottom screen size (battles, Burroughs, choices)", "Tamaño de la pantalla inferior entera (batallas, Burroughs, elecciones)"),
    ("Tela única: o jogo todo numa tela só (PC, recomendado)", "Single screen: all of the game on one (PC, recommended)", "Pantalla única: todo el juego en una (PC, recomendado)"),
    ("Tela de cima grande + de baixo pequena ao lado", "Big top screen + small bottom one beside it", "Superior grande + inferior pequeña al lado"),
    ("Uma sobre a outra (como no 3DS)", "One over the other (as on the 3DS)", "Una sobre otra (como en la 3DS)"),
    ("Lado a lado", "Side by side", "Lado a lado"),
    ("Só a tela de cima", "Top screen only", "Solo la pantalla superior"),
    ("Só a tela de baixo", "Bottom screen only", "Solo la pantalla inferior"),
    ("Tamanho da tela de baixo", "Bottom screen size", "Tamaño de la pantalla inferior"),
    ("Posição da tela de baixo", "Bottom screen place", "Posición de la pantalla inferior"),
    ("Acima à esquerda", "Top left", "Arriba a la izquierda"),
    ("Acima à direita", "Top right", "Arriba a la derecha"),
    ("No meio à direita", "Middle right", "En medio a la derecha"),
    ("Abaixo à esquerda", "Bottom left", "Abajo a la izquierda"),
    ("Abaixo à direita", "Bottom right", "Abajo a la derecha"),
    ("No jogo: F7 ou L3 esconde/mostra a tela de baixo, F9 troca a disposição, F10 troca as telas, F11 tela cheia.",
     "In game: F7 or L3 hides/shows the bottom screen, F9 changes the layout, F10 swaps the screens, F11 full screen.",
     "En el juego: F7 o L3 oculta/muestra la pantalla inferior, F9 cambia la disposición, F10 intercambia, F11 pantalla completa."),
    ("Velocidade", "Speed", "Velocidad"),
    ("30 (como no 3DS)", "30 (as on the 3DS)", "30 (como en la 3DS)"),
    ("A velocidade do jogo não muda: 60 e 120 desenham 1 ou 3 quadros intermediários entre os do jogo.",
     "The game's speed doesn't change: 60 and 120 draw 1 or 3 pictures in between the game's own.",
     "La velocidad del juego no cambia: 60 y 120 dibujan 1 o 3 imágenes intermedias entre las del juego."),
    ("Cada imagem aparece uma vez, sincronizada com o monitor, sem cortes (tearing).",
     "Each picture shows once, in sync with the display, without tearing.",
     "Cada imagen se muestra una vez, sincronizada con el monitor, sin cortes (tearing)."),
    ("(120 FPS com V-Sync precisa de um monitor de 120 Hz ou mais; senão o jogo mostra 60)",
     "(120 FPS with V-Sync needs a 120 Hz display or faster; otherwise the game shows 60)",
     "(120 FPS con V-Sync necesita un monitor de 120 Hz o más; si no, el juego muestra 60)"),
    ("Mostrar FPS na barra de título", "Show FPS in the title bar", "Mostrar FPS en la barra de título"),
    ("Opções avançadas", "Advanced options", "Opciones avanzadas"),
    ("Desenhar o 3D na GPU (necessário para texturas HD, 60/120 FPS)", "Draw the 3D on the GPU (needed for HD textures, 60/120 FPS)", "Dibujar el 3D en la GPU (necesario para texturas HD, 60/120 FPS)"),
    ("Usar pacotes de texturas", "Use texture packs", "Usar paquetes de texturas"),
    ("Apresentação", "Presenter", "Presentación"),
    ("Pré-compilar shaders", "Precompile shaders", "Precompilar shaders"),
    ("Compila antes as variantes de shader que já apareceram nas suas partidas, para não travar ao vê-las de novo. O JOGAR faz isso sozinho quando há variantes novas.",
     "Compiles ahead of time the shader variants your games have met, so they don't stutter when seen again. PLAY does it by itself when there are new ones.",
     "Compila antes las variantes de shader que ya aparecieron en tus partidas, para que no tironeen al verlas de nuevo. JUGAR lo hace solo cuando hay variantes nuevas."),
    ("variantes conhecidas", "known variants", "variantes conocidas"),
    ("Pré-compilando shaders", "Precompiling shaders", "Precompilando shaders"),
    ("Preparando shaders antes de jogar", "Preparing shaders before playing", "Preparando shaders antes de jugar"),
    ("Parar", "Stop", "Detener"),
    ("Pular", "Skip", "Omitir"),
    ("Shaders pré-compilados", "Shaders precompiled", "Shaders precompilados"),
    ("Pré-compilação interrompida (o que já foi feito fica salvo)", "Precompilation stopped (what's done is kept)", "Precompilación detenida (lo ya hecho se conserva)"),
    ("Resolução de render", "Render resolution", "Resolución de render"),
    ("Ícones dos botões", "Button icons", "Iconos de botones"),
    ("Automático (o controle conectado)", "Automatic (the connected controller)", "Automático (el mando conectado)"),
    ("Nintendo 3DS (os do jogo)", "Nintendo 3DS (the game's own)", "Nintendo 3DS (los del juego)"),
    ("Falta o pacote de ícones: gere-o na aba Mods.", "The icon pack is missing: make it in the Mods tab.", "Falta el paquete de iconos: créalo en la pestaña Mods."),
    ("Controle conectado", "Controller connected", "Mando conectado"),
    ("(nenhum controle detectado)", "(no controller found)", "(ningún mando detectado)"),
    ("Clique numa atribuição e aperte a tecla ou o botão do controle novo.", "Click a binding and press the new key or controller button.", "Haz clic en una asignación y pulsa la tecla o el botón del mando nuevo."),
    ("Restaurar teclado", "Reset keyboard", "Restaurar teclado"),
    ("Restaurar controle", "Reset controller", "Restaurar mando"),
    ("Botão do 3DS", "3DS button", "Botón de la 3DS"),
    ("Tecla", "Key", "Tecla"),
    ("Controle", "Controller", "Mando"),
    ("(analógico esquerdo)", "(left stick)", "(stick izquierdo)"),
    ("(analógico direito)", "(right stick)", "(stick derecho)"),
    ("Aperte a tecla ou o botão... (Esc cancela)", "Press the key or button... (Esc cancels)", "Pulsa la tecla o el botón... (Esc cancela)"),
    ("O controle segue a posição dos botões do 3DS: o A do 3DS é o botão da direita (B no Xbox, ○ no PlayStation).",
     "The controller follows the 3DS's button positions: the 3DS's A is the right button (B on Xbox, ○ on PlayStation).",
     "El mando sigue la posición de los botones de la 3DS: el A de la 3DS es el botón de la derecha (B en Xbox, ○ en PlayStation)."),
    ("Áudio", "Audio", "Audio"),
    ("Volume", "Volume", "Volumen"),
    ("Sem som", "Mute", "Silencio"),
    ("Idioma do jogo", "Game language", "Idioma del juego"),
    ("Idioma do sistema do 3DS. Shin Megami Tensei IV (EUA) tem só os textos em inglês.",
     "The 3DS's system language. Shin Megami Tensei IV (USA) has English text only.",
     "Idioma del sistema de la 3DS. Shin Megami Tensei IV (EE. UU.) solo tiene textos en inglés."),
    ("Pacotes de texturas", "Texture packs", "Paquetes de texturas"),
    ("Cada pasta em mods\\00040000000E5C00\\textures é um pacote (formato Citra / Azahar). Desmarcado, ele vai para a pasta 'disabled'.",
     "Each folder in mods\\00040000000E5C00\\textures is a pack (Citra / Azahar format). Unticked, it moves to the 'disabled' folder.",
     "Cada carpeta en mods\\00040000000E5C00\\textures es un paquete (formato Citra / Azahar). Desmarcado, pasa a la carpeta 'disabled'."),
    ("Abrir pasta de mods", "Open the mods folder", "Abrir carpeta de mods"),
    ("Instalar pacote HD...", "Install an HD pack...", "Instalar paquete HD..."),
    ("Atualizar lista", "Refresh", "Actualizar lista"),
    ("Nenhum pacote instalado.", "No pack installed.", "Ningún paquete instalado."),
    ("Ícones de Xbox / PlayStation", "Xbox / PlayStation icons", "Iconos de Xbox / PlayStation"),
    ("Gerar a partir dos .pak...", "Make them from the .pak files...", "Crearlos a partir de los .pak..."),
    ("Escolha Xbox_UI.pak e depois PS4_UI.pak (os pacotes do GameBanana). Precisa do Python.",
     "Pick Xbox_UI.pak and then PS4_UI.pak (the GameBanana packs). Needs Python.",
     "Elige Xbox_UI.pak y luego PS4_UI.pak (los paquetes de GameBanana). Necesita Python."),
    ("instalado", "installed", "instalado"),
    ("não instalado", "not installed", "no instalado"),
    ("Melhorias e cheats", "Enhancements and cheats", "Mejoras y trucos"),
    ("Valem na próxima vez que o jogo abrir (o widescreen é ligado pelo formato da tela, em Gráficos). Também no jogo: Esc, Cheats.",
     "They apply the next time the game starts (widescreen follows the screen shape, in Graphics). Also in game: Esc, Cheats.",
     "Se aplican la próxima vez que se abra el juego (el panorámico sigue el formato de pantalla, en Gráficos). También en el juego: Esc, Trucos."),
    ("JOGAR", "PLAY", "JUGAR"),
    ("Salvar ajustes", "Save settings", "Guardar ajustes"),
    ("Criar relatório", "Make a report", "Crear reporte"),
    ("Sair", "Quit", "Salir"),
    ("Ajustes salvos em config\\settings.toml", "Settings saved in config\\settings.toml", "Ajustes guardados en config\\settings.toml"),
    ("Não foi possível salvar config\\settings.toml", "Could not write config\\settings.toml", "No se pudo escribir config\\settings.toml"),
    ("Não inclui arquivos do jogo: use só a sua própria cópia legal, descriptografada. Não compartilhe o jogo, chaves, saves, código gerado nem assets. Projeto de fãs, sem relação com Atlus, SEGA ou Nintendo.",
     "No game files included: use only your own legally obtained, decrypted copy. Never share the game, keys, saves, generated code or assets. Fan project, not affiliated with Atlus, SEGA or Nintendo.",
     "No incluye archivos del juego: usa solo tu propia copia legal, descifrada. No compartas el juego, claves, partidas, código generado ni assets. Proyecto de fans, sin relación con Atlus, SEGA ni Nintendo."),
    ("Jogo", "Game", "Juego"),
    ("Escolher ROM...", "Choose the ROM...", "Elegir ROM..."),
    ("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA).", "Choose your decrypted Shin Megami Tensei IV (USA) .3ds.", "Elige el .3ds descifrado de Shin Megami Tensei IV (EE. UU.)."),
    ("O jogo ainda não foi compilado: abra Build Mikado.bat.", "The game isn't built yet: open Build Mikado.bat.", "El juego aún no está compilado: abre Build Mikado.bat."),
    ("Pronto. Saves: save\\   Ajustes: config\\settings.toml", "Ready. Saves: save\\   Settings: config\\settings.toml", "Listo. Partidas: save\\   Ajustes: config\\settings.toml"),
    ("update v1.2.0", "update v1.2.0", "actualización v1.2.0"),
    ("sem update ao lado da ROM", "no update next to the ROM", "sin actualización junto a la ROM"),
    ("DLC", "DLC", "DLC"),
    ("Relatório criado", "Report made", "Reporte creado"),
    ("Não foi possível criar o relatório", "Could not make the report", "No se pudo crear el reporte"),
    ("Junta num .zip os logs das duas últimas partidas e config\\settings.toml (sem saves nem arquivos do jogo).",
     "Puts the last two games' logs and config\\settings.toml in a .zip (no saves or game files).",
     "Junta en un .zip los logs de las dos últimas partidas y config\\settings.toml (sin partidas ni archivos del juego)."),
    ("Iniciando o jogo...", "Starting the game...", "Iniciando el juego..."),
    ("Não foi possível iniciar o jogo", "Could not start the game", "No se pudo iniciar el juego"),
    ("Gerando ícones...", "Making the icons...", "Creando los iconos..."),
    ("Ícones gerados", "Icons made", "Iconos creados"),
    ("Falha ao gerar os ícones (veja build\\icons.log)", "Making the icons failed (see build\\icons.log)", "Falló la creación de iconos (ver build\\icons.log)"),
    ("Pacote HD instalado", "HD pack installed", "Paquete HD instalado"),
    ("Falha ao instalar o pacote HD", "Installing the HD pack failed", "Falló la instalación del paquete HD"),
    ("Valores padrão", "Defaults", "Valores por defecto"),
    ("Automático (tamanho das telas x escala)", "Automatic (the screens' size x scale)", "Automático (tamaño de las pantallas x escala)"),
    ("Escala da janela", "Window scale", "Escala de la ventana"),
    ("Personalizada", "Custom", "Personalizada"),
    ("Multiplicador", "Multiplier", "Multiplicador"),
    ("renderiza um pouco acima de 1080 e reduz para a tela (supersampling): o 3DS só escala por números inteiros",
     "renders a little above 1080 and scales down to the screen (supersampling): the 3DS scales by whole numbers only",
     "renderiza un poco por encima de 1080 y reduce a la pantalla (supersampling): la 3DS solo escala por números enteros"),
    ("com o widescreen 16:9:", "with 16:9 widescreen:", "con panorámico 16:9:"),
    ("Os ícones dos prompts seguem as atribuições do controle abaixo (ex.: X do 3DS no botão de baixo mostra A / ×). Eles são refeitos ao salvar ou jogar.",
     "The prompts' icons follow the controller bindings below (e.g. the 3DS's X on the bottom button shows A / ×). They're remade on saving or playing.",
     "Los iconos de los avisos siguen las asignaciones del mando de abajo (ej.: X de la 3DS en el botón inferior muestra A / ×). Se rehacen al guardar o jugar."),
    ("(os ícones serão atualizados ao salvar ou jogar)", "(the icons will be updated on saving or playing)", "(los iconos se actualizarán al guardar o jugar)"),
    ("Para os ícones seguirem as atribuições, gere-os uma vez na aba Mods.", "For the icons to follow the bindings, make them once in the Mods tab.", "Para que los iconos sigan las asignaciones, créalos una vez en la pestaña Mods."),
    ("Atualizando os ícones dos botões...", "Updating the button icons...", "Actualizando los iconos de los botones..."),
    ("Ícones atualizados", "Icons updated", "Iconos actualizados"),
    ("Upscaler", "Upscaler", "Escalador"),
    ("Desligado", "Off", "Desactivado"),
    ("Modo do DLSS", "DLSS mode", "Modo de DLSS"),
    ("DLAA (100%, só antisserrilhado)", "DLAA (100%, antialiasing only)", "DLAA (100%, solo antialiasing)"),
    ("Qualidade (67%)", "Quality (67%)", "Calidad (67%)"),
    ("Equilibrado (58%)", "Balanced (58%)", "Equilibrado (58%)"),
    ("Desempenho (50%)", "Performance (50%)", "Rendimiento (50%)"),
    ("Modelo do DLSS", "DLSS model", "Modelo de DLSS"),
    ("DLSS 4.5 (preset M, recomendado)", "DLSS 4.5 (preset M, recommended)", "DLSS 4.5 (preset M, recomendado)"),
    ("DLSS 4 (preset K, mais leve)", "DLSS 4 (preset K, lighter)", "DLSS 4 (preset K, más ligero)"),
    ("Só GPUs NVIDIA RTX. Com o DLSS ligado, a resolução interna acima é ignorada: o jogo desenha numa fração da tela (o modo) e o DLSS reconstrói em resolução nativa.",
     "NVIDIA RTX GPUs only. With DLSS on, the internal resolution above is ignored: the game draws at a share of the screen (the mode) and DLSS rebuilds it at native resolution.",
     "Solo GPUs NVIDIA RTX. Con DLSS activado, la resolución interna de arriba se ignora: el juego dibuja a una fracción de la pantalla (el modo) y DLSS la reconstruye en resolución nativa."),
    ("Faltam as DLLs do DLSS ao lado do jogo", "The DLSS DLLs are missing next to the game", "Faltan las DLL de DLSS junto al juego"),
    ("Copiar DLLs do Streamline...", "Copy the Streamline DLLs...", "Copiar las DLL de Streamline..."),
    ("Escolha a pasta bin\\x64 do Streamline SDK da NVIDIA (sl.interposer.dll, sl.common.dll, sl.dlss.dll, nvngx_dlss.dll).",
     "Pick the bin\\x64 folder of NVIDIA's Streamline SDK (sl.interposer.dll, sl.common.dll, sl.dlss.dll, nvngx_dlss.dll).",
     "Elige la carpeta bin\\x64 del Streamline SDK de NVIDIA (sl.interposer.dll, sl.common.dll, sl.dlss.dll, nvngx_dlss.dll)."),
    ("DLLs do DLSS copiadas", "DLSS DLLs copied", "DLL de DLSS copiadas"),
    ("Essa pasta não tem as DLLs do DLSS", "That folder doesn't have the DLSS DLLs", "Esa carpeta no tiene las DLL de DLSS"),
    ("DLSS funcionando nesta GPU", "DLSS works on this GPU", "DLSS funciona en esta GPU"),
    ("DLSS não é suportado nesta GPU (o jogo usa a resolução interna)", "DLSS isn't supported on this GPU (the game uses the internal resolution)", "DLSS no es compatible con esta GPU (el juego usa la resolución interna)"),
    ("O suporte da GPU é verificado ao abrir o jogo", "GPU support is checked when the game starts", "La compatibilidad de la GPU se comprueba al abrir el juego"),
    ("Traduções", "Translations", "Traducciones"),
    ("Tradução do jogo", "Game translation", "Traducción del juego"),
    ("Nenhuma (inglês original)", "None (the original English)", "Ninguna (inglés original)"),
    ("Cada pasta em translations\\ é uma tradução no formato do Luma3DS (romfs\\ e code.ips, como em luma\\titles\\00040000000E5C00), em qualquer profundidade.",
     "Each folder in translations\\ is a translation in Luma3DS's layout (romfs\\ and code.ips, as in luma\\titles\\00040000000E5C00), at any depth.",
     "Cada carpeta en translations\\ es una traducción en el formato de Luma3DS (romfs\\ y code.ips, como en luma\\titles\\00040000000E5C00), a cualquier profundidad."),
    ("Abrir pasta de traduções", "Open the translations folder", "Abrir carpeta de traducciones"),
    ("Instalar tradução...", "Install a translation...", "Instalar traducción..."),
    ("Preparar", "Prepare", "Preparar"),
    ("Preparar de novo", "Prepare again", "Preparar de nuevo"),
    ("pronta", "ready", "lista"),
    ("precisa ser preparada (o JOGAR faz isso)", "needs preparing (PLAY does it)", "necesita prepararse (JUGAR lo hace)"),
    ("não é uma tradução de SMT IV (sem romfs\\)", "not an SMT IV translation (no romfs\\)", "no es una traducción de SMT IV (sin romfs\\)"),
    ("Nenhuma tradução em translations\\.", "No translation in translations\\.", "Ninguna traducción en translations\\."),
    ("Preparar adapta a tradução ao port: o code.ips dela, feito para o jogo sem update (v1.0.0), é movido para o código do update v1.2.0, e as texturas traduzidas são redesenhadas sobre o pacote HD (arte em HD, texto traduzido ampliado; fontes letra por letra). Os ícones de Xbox / PlayStation são refeitos sobre elas.",
     "Preparing fits the translation to the port: its code.ips, made for the game without the update (v1.0.0), is moved onto the update v1.2.0's code, and the translated textures are redrawn over the HD pack (HD art, the translated text scaled up; fonts letter by letter). The Xbox / PlayStation icons are remade over them.",
     "Preparar adapta la traducción al port: su code.ips, hecho para el juego sin actualización (v1.0.0), se mueve al código de la actualización v1.2.0, y las texturas traducidas se redibujan sobre el paquete HD (arte en HD, texto traducido ampliado; fuentes letra por letra). Los iconos de Xbox / PlayStation se rehacen sobre ellas."),
    ("Créditos e notas da tradução", "The translation's credits and notes", "Créditos y notas de la traducción"),
    ("Preparando a tradução...", "Preparing the translation...", "Preparando la traducción..."),
    ("Tradução preparada", "Translation prepared", "Traducción preparada"),
    ("Falha ao preparar a tradução (veja build\\translate.log)", "Preparing the translation failed (see build\\translate.log)", "Falló la preparación de la traducción (ver build\\translate.log)"),
    ("Copiando a tradução...", "Copying the translation...", "Copiando la traducción..."),
    ("Tradução instalada", "Translation installed", "Traducción instalada"),
    ("Falha ao instalar a tradução", "Installing the translation failed", "Falló la instalación de la traducción"),
    ("Falta a ferramenta de tradução: abra Build Mikado.bat.", "The translation tool is missing: open Build Mikado.bat.", "Falta la herramienta de traducción: abre Build Mikado.bat."),
    ("Configuração inicial", "First-time setup", "Configuración inicial"),
    ("O jogo é compilado no seu PC a partir da sua cópia: siga os passos abaixo uma vez.",
     "The game is built on your PC from your copy: follow the steps below once.",
     "El juego se compila en tu PC a partir de tu copia: sigue los pasos de abajo una vez."),
    ("1. A ROM", "1. The ROM", "1. La ROM"),
    ("2. Update e DLC", "2. Update and DLC", "2. Actualización y DLC"),
    ("3. Ferramentas", "3. Tools", "3. Herramientas"),
    ("4. Compilar", "4. Build", "4. Compilar"),
    ("Ficam na mesma pasta da ROM, como .cia descriptografados.", "They go in the ROM's folder, as decrypted .cia files.", "Van en la carpeta de la ROM, como .cia descifrados."),
    ("ROM válida: Shin Megami Tensei IV (EUA), descriptografada.", "Valid ROM: Shin Megami Tensei IV (USA), decrypted.", "ROM válida: Shin Megami Tensei IV (EE. UU.), descifrada."),
    ("Não foi possível ler o arquivo.", "The file can't be read.", "No se puede leer el archivo."),
    ("Isto não é uma ROM .3ds / .cci de 3DS.", "This isn't a 3DS .3ds / .cci ROM.", "Esto no es una ROM .3ds / .cci de 3DS."),
    ("Esta ROM não é Shin Megami Tensei IV dos EUA (o port é feito para essa versão).", "This ROM isn't the USA Shin Megami Tensei IV (the port is made for that version).", "Esta ROM no es Shin Megami Tensei IV de EE. UU. (el port está hecho para esa versión)."),
    ("A ROM está criptografada: use uma cópia descriptografada (o port não descriptografa).", "The ROM is encrypted: use a decrypted copy (the port doesn't decrypt).", "La ROM está cifrada: usa una copia descifrada (el port no descifra)."),
    ("Update v1.2.0 encontrado: o port roda o código dele.", "Update v1.2.0 found: the port runs its code.", "Actualización v1.2.0 encontrada: el port ejecuta su código."),
    ("Sem o update v1.2.0: o jogo roda na v1.0.0, a que a tela única usa.", "No v1.2.0 update: the game runs v1.0.0, the one the single screen is made for.", "Sin la actualización v1.2.0: el juego corre la v1.0.0, la que usa la pantalla única."),
    ("Update não encontrado: coloque o .cia do update v1.2.0 (descriptografado) na pasta da ROM. Sem ele o jogo roda na v1.0.0.",
     "No update found: put the v1.2.0 update's .cia (decrypted) in the ROM's folder. Without it the game runs v1.0.0.",
     "Actualización no encontrada: pon el .cia de la v1.2.0 (descifrado) en la carpeta de la ROM. Sin él el juego corre la v1.0.0."),
    ("DLC encontrado.", "DLC found.", "DLC encontrado."),
    ("DLC não encontrado (opcional): coloque o .cia do DLC na pasta da ROM para ter os conteúdos adicionais.",
     "No DLC found (optional): put the DLC's .cia in the ROM's folder for the add-on content.",
     "DLC no encontrado (opcional): pon el .cia del DLC en la carpeta de la ROM para tener el contenido adicional."),
    ("encontrado", "found", "encontrado"),
    ("não encontrado", "not found", "no encontrado"),
    ("Python (para os ícones de Xbox/PS e o botão Sair do Jogo do Burroughs)", "Python (for the Xbox/PS icons and the Burroughs menu's Exit Game button)", "Python (para los iconos de Xbox/PS y el botón Salir del juego de Burroughs)"),
    ("Instalar Python", "Install Python", "Instalar Python"),
    ("Sem Python, o jogo funciona, mas sem os ícones de Xbox/PS e sem o botão Sair do Jogo no menu Burroughs.",
     "Without Python the game works, but without the Xbox/PS icons and the Burroughs menu's Exit Game button.",
     "Sin Python el juego funciona, pero sin los iconos de Xbox/PS ni el botón Salir del juego en Burroughs."),
    ("Verificar de novo", "Check again", "Comprobar de nuevo"),
    ("Compilar o jogo", "Build the game", "Compilar el juego"),
    ("Leva de 20 a 40 minutos na primeira vez, com internet (o recompilador é baixado). O PC pode ficar lento enquanto isso.",
     "Takes 20 to 40 minutes the first time, online (the recompiler is downloaded). The PC may be slow meanwhile.",
     "Tarda de 20 a 40 minutos la primera vez, con internet (se descarga el recompilador). El PC puede ir lento mientras tanto."),
    ("Cancelar", "Cancel", "Cancelar"),
    ("Abrir o log", "Open the log", "Abrir el log"),
    ("Compilando", "Building", "Compilando"),
    ("Preparando as ferramentas", "Getting the tools ready", "Preparando las herramientas"),
    ("Lendo a ROM", "Reading the ROM", "Leyendo la ROM"),
    ("Procurando update e DLC", "Looking for the update and DLC", "Buscando actualización y DLC"),
    ("Baixando o recompilador", "Downloading the recompiler", "Descargando el recompilador"),
    ("Traduzindo o código do jogo para C (a parte mais longa)", "Turning the game's code into C (the longest part)", "Traduciendo el código del juego a C (la parte más larga)"),
    ("Aplicando as correções do port", "Applying the port's changes", "Aplicando los cambios del port"),
    ("Compilando o programa", "Building the program", "Compilando el programa"),
    ("Finalizando", "Finishing", "Terminando"),
    ("Preparando a ferramenta de traduções", "Building the translation tool", "Preparando la herramienta de traducciones"),
    ("Jogo compilado! Ajuste o que quiser nas abas e clique em JOGAR.", "Game built! Set what you like in the tabs and click PLAY.", "¡Juego compilado! Ajusta lo que quieras en las pestañas y pulsa JUGAR."),
    ("A compilação parou.", "The build stopped.", "La compilación se detuvo."),
    ("A compilação foi cancelada.", "The build was cancelled.", "La compilación fue cancelada."),
    ("A ROM ou o .cia estão criptografados: use cópias descriptografadas.", "The ROM or a .cia is encrypted: use decrypted copies.", "La ROM o un .cia están cifrados: usa copias descifradas."),
    ("Disco cheio: libere uns 10 GB e compile de novo.", "The disk is full: free about 10 GB and build again.", "Disco lleno: libera unos 10 GB y compila de nuevo."),
    ("Veja o log para os detalhes; compile de novo depois de corrigir.", "See the log for the details; build again once it's fixed.", "Mira el log para los detalles; compila de nuevo tras corregirlo."),
    ("Preparando o botão Sair do Jogo...", "Preparing the Exit Game button...", "Preparando el botón Salir del juego..."),
    ("Botão Sair do Jogo pronto", "Exit Game button ready", "Botón Salir del juego listo"),
    ("Falha ao preparar o botão Sair do Jogo (veja build\\exit.log)", "Preparing the Exit Game button failed (see build\\exit.log)", "Falló la preparación del botón Salir del juego (ver build\\exit.log)"),
    // [MIKADO] T153: the installer
    ("1. O que instalar", "1. What to install", "1. Qué instalar"),
    ("Baixar a versão nova (uns 40 MB)", "Download the new version (about 40 MB)", "Descargar la versión nueva (unos 40 MB)"),
    ("Colocar os arquivos novos", "Put the new files in", "Colocar los archivos nuevos"),
    ("Atualizando", "Updating", "Actualizando"),
    ("Atualizar", "Update", "Actualizar"),
    ("Depois", "Later", "Después"),
    ("Terminar", "Finish", "Terminar"),
    ("Ver no GitHub", "See on GitHub", "Ver en GitHub"),
    ("Versões novas", "New versions", "Versiones nuevas"),
    ("Versão nova", "New version", "Versión nueva"),
    ("Você tem a", "You have", "Tienes la"),
    ("Procurando...", "Checking...", "Buscando..."),
    ("Procurar agora", "Check now", "Buscar ahora"),
    ("Procurar uma versão nova no GitHub ao abrir (nada sobre você é enviado)", "Check GitHub for a new version when this opens (nothing about you is sent)", "Buscar una versión nueva en GitHub al abrir (no se envía nada sobre ti)"),
    ("Você já tem a versão mais nova.", "You already have the newest version.", "Ya tienes la versión más nueva."),
    ("Não foi possível procurar uma versão nova: confira a internet.", "Could not check for a new version: check the internet.", "No se pudo buscar una versión nueva: revisa internet."),
    ("Falta terminar a atualização", "The update isn't finished", "Falta terminar la actualización"),
    ("Os arquivos já são da versão", "The files are already from", "Los archivos ya son de la"),
    ("Falta compilar o jogo de novo no seu PC, o que costuma levar alguns minutos.", "The game still has to be rebuilt on your PC, which usually takes a few minutes.", "Falta compilar el juego de nuevo en tu PC, lo que suele tardar unos minutos."),
    ("Baixa uns 40 MB e compila o jogo de novo no seu PC, o que costuma levar alguns minutos. Seus saves e ajustes ficam.", "Downloads about 40 MB and rebuilds the game on your PC, which usually takes a few minutes. Your saves and settings stay.", "Descarga unos 40 MB y compila el juego de nuevo en tu PC, lo que suele tardar unos minutos. Tus partidas y ajustes se conservan."),
    ("Baixa uns 40 MB e compila o jogo de novo no seu PC: desta vez 20 a 40 minutos, como na primeira. Seus saves e ajustes ficam.", "Downloads about 40 MB and rebuilds the game on your PC: 20 to 40 minutes this time, like the first install. Your saves and settings stay.", "Descarga unos 40 MB y compila el juego de nuevo en tu PC: esta vez de 20 a 40 minutos, como la primera. Tus partidas y ajustes se conservan."),
    ("Feche o jogo primeiro.", "Close the game first.", "Cierra el juego primero."),
    ("Os arquivos novos não puderam ser colocados; nada mudou.", "The new files could not be put in; nothing changed.", "No se pudieron colocar los archivos nuevos; nada cambió."),
    ("O jogo não foi compilado de novo.", "The game was not rebuilt.", "El juego no se compiló de nuevo."),
    ("A atualização parou.", "The update stopped.", "La actualización se detuvo."),
    ("A versão de antes voltou e funciona como antes.", "The version from before is back and works as it did.", "La versión anterior ha vuelto y funciona como antes."),
    ("Atualização concluída! Clique em JOGAR.", "Update complete! Click PLAY.", "¡Actualización terminada! Pulsa JUGAR."),
    ("2. O jogo", "2. The game", "2. El juego"),
    ("3. Verificação do PC", "3. PC check", "3. Comprobación del PC"),
    ("4. Instalar", "4. Install", "4. Instalar"),
    ("Instalar", "Install", "Instalar"),
    ("Instalação", "Install", "Instalación"),
    ("Tudo", "Everything", "Todo"),
    ("Apenas o jogo", "Just the game", "Solo el juego"),
    ("Jogo + Texturas HD", "Game + HD textures", "Juego + texturas HD"),
    ("Jogo + Tradução", "Game + translation", "Juego + traducción"),
    ("Jogo + Texturas HD + Tradução", "Game + HD textures + translation", "Juego + texturas HD + traducción"),
    ("Jogo + DLSS", "Game + DLSS", "Juego + DLSS"),
    ("Jogo + Texturas HD + DLSS", "Game + HD textures + DLSS", "Juego + texturas HD + DLSS"),
    ("Jogo + Novas Implementações (ícones novos + opção Exit Game)", "Game + new features (new icons + Exit Game option)", "Juego + novedades (iconos nuevos + opción Exit Game)"),
    ("Jogo + Texturas HD + Novas Implementações", "Game + HD textures + new features", "Juego + texturas HD + novedades"),
    ("O jogo é compilado no seu PC a partir da sua cópia, uma ROM .3ds descriptografada. O DLC (.cia) pode ficar na mesma pasta. Deixe o update v1.2.0 fora dela: a tela única usa o jogo sem ele.", "The game is built on your PC from your own copy, a decrypted .3ds ROM. The DLC (.cia) can go in the same folder. Leave the v1.2.0 update out of it: the single screen uses the game without it.", "El juego se compila en tu PC a partir de tu copia, una ROM .3ds descifrada. El DLC (.cia) puede ir en la misma carpeta. Deja fuera la actualización v1.2.0: la pantalla única usa el juego sin ella."),
    ("winget (instala as ferramentas que faltam)", "winget (installs the missing tools)", "winget (instala las herramientas que faltan)"),
    ("Falta o winget (\"Instalador de Aplicativo\" da Microsoft Store): instale-o e abra o SMTIV_PC de novo.", "winget is missing (\"App Installer\" from the Microsoft Store): install it and open SMTIV_PC again.", "Falta winget (\"Instalador de aplicación\" de Microsoft Store): instálalo y abre SMTIV_PC de nuevo."),
    ("curl e tar do Windows (fazem os downloads)", "Windows' curl and tar (for the downloads)", "curl y tar de Windows (hacen las descargas)"),
    ("Faltam o curl e o tar do Windows (Windows 10 1803 ou mais novo).", "Windows' curl and tar are missing (Windows 10 1803 or newer).", "Faltan curl y tar de Windows (Windows 10 1803 o más nuevo)."),
    ("Vulkan (o jogo desenha com ele)", "Vulkan (the game draws with it)", "Vulkan (el juego dibuja con él)"),
    ("Vulkan não encontrado: atualize o driver da placa de vídeo.", "Vulkan not found: update the graphics card driver.", "Vulkan no encontrado: actualiza el driver de la tarjeta gráfica."),
    ("será instalado", "will be installed", "se instalará"),
    ("não é necessário", "not needed", "no hace falta"),
    ("Texturas HD: serão baixadas (652 MB)", "HD textures: will be downloaded (652 MB)", "Texturas HD: se descargarán (652 MB)"),
    ("Texturas HD: já instaladas", "HD textures: already installed", "Texturas HD: ya instaladas"),
    ("Tradução PT-BR (Equipe Amala): já baixada", "PT-BR translation (Equipe Amala): already downloaded", "Traducción PT-BR (Equipe Amala): ya descargada"),
    ("Tradução PT-BR (Equipe Amala): será baixada do Mikado original (114 MB)", "PT-BR translation (Equipe Amala): will be downloaded from the original Mikado (114 MB)", "Traducción PT-BR (Equipe Amala): se descargará del Mikado original (114 MB)"),
    ("Baixar a tradução PT-BR do Mikado original (114 MB)", "Download the PT-BR translation from the original Mikado (114 MB)", "Descargar la traducción PT-BR del Mikado original (114 MB)"),
    ("Baixar os ícones de Xbox / PlayStation do Mikado original (2 MB)", "Download the Xbox / PlayStation icons from the original Mikado (2 MB)", "Descargar los iconos de Xbox / PlayStation del Mikado original (2 MB)"),
    ("NVIDIA DLSS (Streamline 2.14.16): incluído no port", "NVIDIA DLSS (Streamline 2.14.16): included with the port", "NVIDIA DLSS (Streamline 2.14.16): incluido en el port"),
    ("As DLLs do DLSS não estão em third_party\\streamline\\bin\\x64: baixe o port de novo.", "The DLSS DLLs are not in third_party\\streamline\\bin\\x64: download the port again.", "Las DLL de DLSS no están en third_party\\streamline\\bin\\x64: descarga el port de nuevo."),
    ("Placa de vídeo NVIDIA RTX", "NVIDIA RTX graphics card", "Tarjeta gráfica NVIDIA RTX"),
    ("O DLSS só funciona em placas NVIDIA RTX: nesta o jogo usa a resolução interna", "DLSS only works on NVIDIA RTX cards: on this one the game uses the internal resolution", "DLSS solo funciona en tarjetas NVIDIA RTX: en esta el juego usa la resolución interna"),
    ("Ícones de Xbox / PlayStation: já baixados", "Xbox / PlayStation icons: already downloaded", "Iconos de Xbox / PlayStation: ya descargados"),
    ("Ícones de Xbox / PlayStation: serão baixados do Mikado original (2 MB)", "Xbox / PlayStation icons: will be downloaded from the original Mikado (2 MB)", "Iconos de Xbox / PlayStation: se descargarán del Mikado original (2 MB)"),
    ("Instalar o Rust (compilador)", "Install Rust (compiler)", "Instalar Rust (compilador)"),
    ("Instalar o MSYS2 e o compilador C (GCC)", "Install MSYS2 and the C compiler (GCC)", "Instalar MSYS2 y el compilador C (GCC)"),
    ("Instalar o Git", "Install Git", "Instalar Git"),
    ("Instalar o Python", "Install Python", "Instalar Python"),
    ("Baixar e instalar as texturas HD (SMT IV HD 1.3, 652 MB)", "Download and install the HD textures (SMT IV HD 1.3, 652 MB)", "Descargar e instalar las texturas HD (SMT IV HD 1.3, 652 MB)"),
    ("Compilar o jogo (20 a 40 minutos na primeira vez)", "Build the game (20 to 40 minutes the first time)", "Compilar el juego (20 a 40 minutos la primera vez)"),
    ("Instalar o NVIDIA DLSS (incluído no port)", "Install NVIDIA DLSS (included with the port)", "Instalar NVIDIA DLSS (incluido en el port)"),
    ("Compilar a ferramenta de traduções", "Build the translation tool", "Compilar la herramienta de traducciones"),
    ("Preparar a tradução PT-BR", "Prepare the PT-BR translation", "Preparar la traducción PT-BR"),
    ("Gerar os ícones de Xbox / PlayStation", "Make the Xbox / PlayStation icons", "Generar los iconos de Xbox / PlayStation"),
    ("Preparar o botão Sair do Jogo", "Prepare the Exit Game button", "Preparar el botón Salir del juego"),
    ("O Rust não foi instalado.", "Rust was not installed.", "Rust no se instaló."),
    ("O compilador C (GCC) não foi instalado.", "The C compiler (GCC) was not installed.", "El compilador C (GCC) no se instaló."),
    ("O Git não foi instalado.", "Git was not installed.", "Git no se instaló."),
    ("O Python não foi instalado.", "Python was not installed.", "Python no se instaló."),
    ("A ferramenta de traduções não compilou (veja build\\install.log).", "The translation tool did not build (see build\\install.log).", "La herramienta de traducciones no compiló (ver build\\install.log)."),
    ("Veja o log:", "See the log:", "Mira el log:"),
    ("Instalação concluída! Ajuste o que quiser nas abas e clique em JOGAR.", "Install complete! Adjust what you like in the tabs and click PLAY.", "¡Instalación terminada! Ajusta lo que quieras en las pestañas y pulsa JUGAR."),
    ("A instalação parou.", "The install stopped.", "La instalación se detuvo."),
    ("A instalação parou em", "The install stopped at", "La instalación se detuvo en"),
    ("Instalação cancelada", "Install cancelled", "Instalación cancelada"),
    ("Tudo o que essa opção usa já está instalado: Instalar só aplica a escolha.", "Everything this option uses is already installed: Install only applies the choice.", "Todo lo que usa esta opción ya está instalado: Instalar solo aplica la elección."),
    ("Extraindo...", "Extracting...", "Extrayendo..."),
    ("Baixando", "Downloading", "Descargando"),
    ("total", "total", "total"),
    ("O Windows pode pedir permissão para instalar as ferramentas. O PC pode ficar lento enquanto o jogo compila.", "Windows may ask for permission to install the tools. The PC may be slow while the game builds.", "Windows puede pedir permiso para instalar las herramientas. El PC puede ir lento mientras se compila el juego."),
    ("Resolva os itens marcados com ✖ para instalar.", "Fix the items marked ✖ to install.", "Resuelve los elementos marcados con ✖ para instalar."),
    ("Créditos", "Credits", "Créditos"),
    ("Créditos e licenças", "Credits and licenses", "Créditos y licencias"),
    ("Copiar as DLLs do DLSS incluídas", "Copy the included DLSS DLLs", "Copiar las DLL de DLSS incluidas"),
    ("Falta a ferramenta de tradução: instale uma opção com Tradução na aba Instalação.", "The translation tool is missing: install an option with Translation in the Install tab.", "Falta la herramienta de traducción: instala una opción con Traducción en la pestaña Instalación."),
    ("Compilador C não encontrado: instale de novo pela aba Instalação.", "C compiler not found: install again from the Install tab.", "Compilador C no encontrado: instala de nuevo desde la pestaña Instalación."),
    ("Não foi possível baixar o recompilador: confira a internet e instale de novo.", "Could not download the recompiler: check the internet and install again.", "No se pudo descargar el recompilador: revisa internet e instala de nuevo."),
    ("Veja o log para os detalhes; instale de novo depois de corrigir.", "See the log for the details; install again after fixing it.", "Mira el log para los detalles; instala de nuevo después de corregirlo."),
    ("Shin Megami Tensei IV © ATLUS / SEGA. Nada do jogo vem com este programa: o ícone da janela é o da sua cópia. Projeto de fãs, sem relação com Atlus, SEGA, Nintendo ou NVIDIA.", "Shin Megami Tensei IV © ATLUS / SEGA. Nothing of the game comes with this program: the window's icon is your copy's own. A fan project, not affiliated with Atlus, SEGA, Nintendo or NVIDIA.", "Shin Megami Tensei IV © ATLUS / SEGA. Nada del juego viene con este programa: el icono de la ventana es el de tu copia. Proyecto de fans, sin relación con Atlus, SEGA, Nintendo o NVIDIA."),
    ("Mikado: StarHelel (github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled). Esta versão acrescenta a tela única.", "Mikado: StarHelel (github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled). This version adds the single screen.", "Mikado: StarHelel (github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled). Esta versión añade la pantalla única."),
    ("Uso de IA: quase todo o código do Mikado e desta versão foi escrito com IA (Claude, pelo Claude Code), dirigido e testado por pessoas. Nenhuma arte, texto ou som do jogo foi gerado com IA para este projeto.", "AI use: almost all of Mikado's code and of this version's was written with AI (Claude, through Claude Code), directed and tested by people. No game art, text or sound was generated with AI for this project.", "Uso de IA: casi todo el código de Mikado y de esta versión se escribió con IA (Claude, con Claude Code), dirigido y probado por personas. Ningún arte, texto o sonido del juego se generó con IA para este proyecto."),
    ("Port: recompilação estática com o 3dsrecomp e o runtime Zakuro (fearkov), a partir do smt4-recomp (Invictus-potens).", "Port: static recompilation with 3dsrecomp and the Zakuro runtime (fearkov), from smt4-recomp (Invictus-potens).", "Port: recompilación estática con 3dsrecomp y el runtime Zakuro (fearkov), a partir de smt4-recomp (Invictus-potens)."),
    ("NVIDIA DLSS: este programa usa o NVIDIA DLSS SDK e o NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation. NVIDIA, RTX e DLSS são marcas da NVIDIA Corporation. Licenças em third_party\\streamline.", "NVIDIA DLSS: this program uses the NVIDIA DLSS SDK and the NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation. NVIDIA, RTX and DLSS are trademarks of NVIDIA Corporation. Licenses in third_party\\streamline.", "NVIDIA DLSS: este programa usa el NVIDIA DLSS SDK y el NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation. NVIDIA, RTX y DLSS son marcas de NVIDIA Corporation. Licencias en third_party\\streamline."),
    ("Tradução PT-BR v1.0: Equipe Amala (líder do projeto: Zeros7), com as equipes de tradução, revisão, edição e testes; créditos completos em \"Leia isso.txt\", na pasta da tradução.", "PT-BR translation v1.0: Equipe Amala (project lead: Zeros7), with its translation, review, editing and testing teams; full credits in \"Leia isso.txt\", in the translation folder.", "Traducción PT-BR v1.0: Equipe Amala (líder del proyecto: Zeros7), con sus equipos de traducción, revisión, edición y pruebas; créditos completos en \"Leia isso.txt\", en la carpeta de la traducción."),
    ("Texturas HD: pacote SMT IV HD 1.3 (formato Citra / Azahar), dos seus autores; baixado pelo instalador.", "HD textures: the SMT IV HD 1.3 pack (Citra / Azahar format), by its authors; downloaded by the installer.", "Texturas HD: paquete SMT IV HD 1.3 (formato Citra / Azahar), de sus autores; lo descarga el instalador."),
    ("Ícones de Xbox / PlayStation: pacotes Xbox_UI.pak e PS4_UI.pak do GameBanana, dos seus autores; baixados pelo instalador.", "Xbox / PlayStation icons: the Xbox_UI.pak and PS4_UI.pak packs from GameBanana, by their authors; downloaded by the installer.", "Iconos de Xbox / PlayStation: paquetes Xbox_UI.pak y PS4_UI.pak de GameBanana, de sus autores; los descarga el instalador."),
];

impl Lang {
    fn t(self, pt: &'static str) -> &'static str {
        if self == Lang::Pt {
            return pt;
        }
        match TEXT.iter().find(|(key, _, _)| *key == pt) {
            Some((_, en, es)) => if self == Lang::En { en } else { es },
            None => pt,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Lang::Pt => "pt",
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    fn from_code(code: &str) -> Lang {
        match code {
            "en" => Lang::En,
            "es" => Lang::Es,
            _ => Lang::Pt,
        }
    }

    /// for a first start: Windows' own when the launcher speaks it, else English
    fn of_windows() -> Lang {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: it takes nothing and only reads the user's setting
        Lang::of_id(unsafe { GetUserDefaultUILanguage() })
    }

    /// by a Windows language id, whose low ten bits are the language
    fn of_id(id: u16) -> Lang {
        match id & 0x3FF {
            0x16 => Lang::Pt,
            0x0A => Lang::Es,
            _ => Lang::En,
        }
    }
}

/// [MIKADO] T150: the ROM is Shin Megami Tensei IV (USA), as a decrypted .3ds / .cci: an NCSD image whose first
/// partition's NCCH has the game's program id and the NoCrypto flag (or a fixed key: no encryption the port can't read)
fn check_rom(path: &Path) -> Result<(), &'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|_| "Não foi possível ler o arquivo.")?;
    let mut head = [0u8; 0x200];
    file.read_exact(&mut head).map_err(|_| "Isto não é uma ROM .3ds / .cci de 3DS.")?;
    let ncch_at = if &head[0x100..0x104] == b"NCSD" {
        u32::from_le_bytes(head[0x120..0x124].try_into().unwrap()) as u64 * 0x200
    } else if &head[0x100..0x104] == b"NCCH" {
        0
    } else {
        return Err("Isto não é uma ROM .3ds / .cci de 3DS.");
    };
    let mut ncch = [0u8; 0x200];
    file.seek(SeekFrom::Start(ncch_at)).and_then(|_| file.read_exact(&mut ncch)).map_err(|_| "Isto não é uma ROM .3ds / .cci de 3DS.")?;
    if &ncch[0x100..0x104] != b"NCCH" {
        return Err("Isto não é uma ROM .3ds / .cci de 3DS.");
    }
    let program_id = u64::from_le_bytes(ncch[0x118..0x120].try_into().unwrap());
    if program_id != 0x0004_0000_000E_5C00 {
        return Err("Esta ROM não é Shin Megami Tensei IV dos EUA (o port é feito para essa versão).");
    }
    // flags[7]: bit 2 NoCrypto, bit 0 a fixed key
    if ncch[0x18F] & 0x05 == 0 {
        return Err("A ROM está criptografada: use uma cópia descriptografada (o port não descriptografa).");
    }
    Ok(())
}

/// the game's own icon, from the player's copy: the 48x48 picture in its SMDH (the ExeFS file "icon"), RGB565 in tiles of
/// 8x8 pixels
fn game_icon(path: &Path) -> Option<egui::IconData> {
    use std::io::{Read, Seek, SeekFrom};
    const SIDE: usize = 48;
    let mut file = std::fs::File::open(path).ok()?;
    let mut read = |at: u64, len: usize| -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; len];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    let word = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as u64;
    let head = read(0, 0x200)?;
    let ncch_at = if &head[0x100..0x104] == b"NCSD" { word(&head, 0x120) * 0x200 } else { 0 };
    let ncch = read(ncch_at, 0x200)?;
    if &ncch[0x100..0x104] != b"NCCH" {
        return None;
    }
    let exefs = ncch_at + word(&ncch, 0x1A0) * 0x200;
    let files = read(exefs, 0x200)?;
    let entry = files.chunks_exact(16).take(10).find(|entry| entry.starts_with(b"icon\0"))?;
    let smdh = read(exefs + 0x200 + word(entry, 8), 0x36C0)?;
    if !smdh.starts_with(b"SMDH") {
        return None;
    }
    let mut rgba = vec![0xFF; SIDE * SIDE * 4];
    for (i, pixel) in smdh[0x24C0..].chunks_exact(2).enumerate() {
        let (tile, i) = (i / 64, i % 64);
        let bit = |n: usize| i >> n & 1;
        let x = tile % (SIDE / 8) * 8 + (bit(0) | bit(2) << 1 | bit(4) << 2);
        let y = tile / (SIDE / 8) * 8 + (bit(1) | bit(3) << 1 | bit(5) << 2);
        let colour = u16::from_le_bytes([pixel[0], pixel[1]]);
        let channel = |shift: u16, bits: u32| {
            let most = (1u32 << bits) - 1;
            ((colour >> shift) as u32 & most) * 255 / most
        };
        let at = (y * SIDE + x) * 4;
        rgba[at] = channel(11, 5) as u8;
        rgba[at + 1] = channel(5, 6) as u8;
        rgba[at + 2] = channel(0, 5) as u8;
    }
    Some(egui::IconData { rgba, width: SIDE as u32, height: SIDE as u32 })
}

/// [MIKADO] T150: the tools building the game needs, where they were found
#[derive(Clone, Default)]
struct Tools {
    cargo: Option<PathBuf>,
    /// rustup's default toolchain is the GNU one the port builds with
    gnu: bool,
    gcc: bool,
    git: bool,
    /// [MIKADO] T153: a Python that runs, also one installed since the launcher started (not on its PATH yet)
    python: Option<PathBuf>,
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}

fn system32(name: &str) -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("System32").join(name)
}

impl Tools {
    fn find() -> Tools {
        let cargo = [home().join(".cargo").join("bin").join("cargo.exe")].into_iter().find(|p| p.is_file()).or_else(|| on_path("cargo.exe"));
        let rustup = std::fs::read_to_string(home().join(".rustup").join("settings.toml")).unwrap_or_default();
        let gnu = rustup.lines().any(|l| l.starts_with("default_toolchain") && l.contains("windows-gnu"));
        let gcc = Path::new(r"C:\msys64\ucrt64\bin\gcc.exe").is_file() || on_path("gcc.exe").is_some();
        let git = on_path("git.exe").is_some() || Path::new(r"C:\Program Files\Git\cmd\git.exe").is_file();
        Tools { cargo, gnu, gcc, git, python: find_python() }
    }
}

/// [MIKADO] T153: a python.exe that runs: on PATH (not the Microsoft Store's, which only opens the Store), or where
/// the Python installer puts it
fn find_python() -> Option<PathBuf> {
    let runs = |exe: &Path| {
        let mut probe = Command::new(exe);
        probe.args(["-c", "import sys"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        no_window(&mut probe);
        probe.status().is_ok_and(|s| s.success())
    };
    let mut found: Vec<PathBuf> = on_path("python.exe").into_iter().collect();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Programs").join("Python");
    for base in [local, PathBuf::from(r"C:\Program Files")] {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&base)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Python3")))
            .collect();
        dirs.sort();
        found.extend(dirs.into_iter().rev().map(|d| d.join("python.exe")));
    }
    found.into_iter().filter(|p| p.is_file()).find(|p| runs(p))
}

fn winget() -> Option<PathBuf> {
    on_path("winget.exe").or_else(|| {
        let apps = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?.join("Microsoft").join("WindowsApps").join("winget.exe");
        apps.exists().then_some(apps)
    })
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|p| p.join(name)).find(|p| p.is_file()))
}

/// [MIKADO] T150: PATH with the tools' folders first, for the build
fn tool_path() -> std::ffi::OsString {
    let mut paths = vec![home().join(".cargo").join("bin"), PathBuf::from(r"C:\msys64\ucrt64\bin"), PathBuf::from(r"C:\Program Files\Git\cmd")];
    if let Some(old) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&old));
    }
    std::env::join_paths(paths).unwrap_or_default()
}

/// [MIKADO] T150: installs Python with winget in a window of its own, the player watching
fn install_python() {
    let _ = Command::new("cmd")
        .args(["/c", "start", "Python", "cmd", "/c", "winget install -e --id Python.Python.3.12 --source winget --accept-package-agreements --accept-source-agreements & pause"])
        .spawn();
}

fn open_log(path: &Path) {
    let _ = Command::new("notepad").arg(path).spawn();
}

/// [MIKADO] T150: the game build's steps, as tools/build prints them ("== 1. tools" .. "== done")
const BUILD_STEPS: usize = 7;

fn game_stage(root: &Path) -> (usize, &'static str) {
    let text = log_tail(root);
    let last = text.lines().rev().find_map(|l| l.strip_prefix("== ")).unwrap_or("");
    match last {
        // "2b" comes after "3" (the recompiler's fetched before the update is read)
        l if l.starts_with("2b") => (3, "Procurando update e DLC"),
        l if l.starts_with('2') => (2, "Lendo a ROM"),
        l if l.starts_with('3') => (3, "Baixando o recompilador"),
        l if l.starts_with('4') => (4, "Traduzindo o código do jogo para C (a parte mais longa)"),
        l if l.starts_with('5') => (5, "Aplicando as correções do port"),
        l if l.starts_with('6') => (6, "Compilando o programa"),
        l if l.starts_with('7') || l.starts_with("done") => (7, "Finalizando"),
        _ => (1, "Preparando as ferramentas"),
    }
}

/// the end of the build's log
fn log_tail(root: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(root.join("build").join("build_game.log")) else { return String::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(256 * 1024)));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// [MIKADO] T150: why the build stopped, its last error line and what to do about it
fn build_failure(root: &Path) -> (String, &'static str) {
    let text = log_tail(root);
    let line = text.lines().rev().find(|l| l.trim_start().starts_with("error")).unwrap_or("").trim().to_owned();
    let lower = text.to_lowercase();
    let hint = if lower.contains("encrypted") || lower.contains("decrypt") {
        "A ROM ou o .cia estão criptografados: use cópias descriptografadas."
    } else if lower.contains("there is not enough space") || lower.contains("os error 112") || lower.contains("no space left") {
        "Disco cheio: libere uns 10 GB e compile de novo."
    } else if lower.contains("gcc") && (lower.contains("not found") || lower.contains("program not found") || lower.contains("os error 2")) {
        "Compilador C não encontrado: instale de novo pela aba Instalação."
    } else if lower.contains("git") && (lower.contains("could not") || lower.contains("failed") || lower.contains("unable to access")) {
        "Não foi possível baixar o recompilador: confira a internet e instale de novo."
    } else {
        "Veja o log para os detalhes; instale de novo depois de corrigir."
    };
    (line.chars().take(240).collect(), hint)
}

// ------------------------------------------------------------------------------------------------ [MIKADO] T153: installer

/// what's installed besides the game (the base game, its update and DLC)
#[derive(Clone, Copy, PartialEq, Debug)]
struct Parts {
    hd: bool,
    translation: bool,
    dlss: bool,
    /// the port's new things: the Xbox / PlayStation button icons and Exit Game
    extras: bool,
}

const fn parts(hd: bool, translation: bool, dlss: bool, extras: bool) -> Parts {
    Parts { hd, translation, dlss, extras }
}

/// the installer's choices, as the player asked for them
const CHOICES: [(&str, Parts); 9] = [
    ("Apenas o jogo", parts(false, false, false, false)),
    ("Jogo + Texturas HD", parts(true, false, false, false)),
    ("Jogo + Tradução", parts(false, true, false, false)),
    ("Jogo + Texturas HD + Tradução", parts(true, true, false, false)),
    ("Jogo + DLSS", parts(false, false, true, false)),
    ("Jogo + Texturas HD + DLSS", parts(true, false, true, false)),
    ("Jogo + Novas Implementações (ícones novos + opção Exit Game)", parts(false, false, false, true)),
    ("Jogo + Texturas HD + Novas Implementações", parts(true, false, false, true)),
    ("Tudo", parts(true, true, true, true)),
];

/// the one picked on a first start: HD textures and new features. the translation is for who reads it, and DLSS takes an
/// RTX card
const FIRST_CHOICE: usize = 7;

/// the HD texture pack (SMT IV HD 1.3, Citra / Azahar format), its download and its size
const HD_URL: &str = "https://drive.usercontent.google.com/download?id=1LYP4cCZS1r9oWYX75I0Rp1oqDNsyQayn&export=download&confirm=t";
const HD_SIZE: u64 = 683_278_114;
/// the PT-BR translation, in translations\
const TRANSLATION_PT: &str = "Shin Megami Tensei IV PT-BR v1.0";

/// what is made of ATLUS's games isn't in this repository. the options that use it download it from the original Mikado
/// (StarHelel), each file checked against the one it is known to be: the Xbox / PlayStation button packs, ...
const PACKS_URL: &str =
    "https://raw.githubusercontent.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled/dec5bfca219e276d888e7b174b2e6495083696ad/tools/padicons/packs/";
const PACKS: [(&str, &str); 2] = [
    ("Xbox_UI.pak", "e548e79b7be15fa7f40191ecae88d24f7cadf135355368c972b31a929b8ad14f"),
    ("PS4_UI.pak", "c0a3a17b2e695ba444bd6c8737a193510c904228e1e9103c6fc3b70a1fe4f40a"),
];
/// ... and the PT-BR translation, in the original's own download
const ORIGINAL_URL: &str = "https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled/releases/download/v1.0.0/SMTIV_PC-v1.0.0.zip";
const ORIGINAL_SIZE: u64 = 119_082_647;
const ORIGINAL_SUM: &str = "2cc7b9a40a53fb2fca5bea13f279fbb760d82b7521e7b2d831108c1f5c599b59";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Rust,
    Gcc,
    Git,
    Python,
    Hd,
    Game,
    Dlss,
    TranslationFiles,
    TranslateTool,
    Translation,
    Packs,
    Icons,
    Exit,
    /// [MIKADO] a new version of the port (update.rs)
    GetUpdate,
    PlaceUpdate,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Rust => "Instalar o Rust (compilador)",
            Step::Gcc => "Instalar o MSYS2 e o compilador C (GCC)",
            Step::Git => "Instalar o Git",
            Step::Python => "Instalar o Python",
            Step::Hd => "Baixar e instalar as texturas HD (SMT IV HD 1.3, 652 MB)",
            Step::Game => "Compilar o jogo (20 a 40 minutos na primeira vez)",
            Step::Dlss => "Instalar o NVIDIA DLSS (incluído no port)",
            Step::TranslationFiles => "Baixar a tradução PT-BR do Mikado original (114 MB)",
            Step::TranslateTool => "Compilar a ferramenta de traduções",
            Step::Translation => "Preparar a tradução PT-BR",
            Step::Packs => "Baixar os ícones de Xbox / PlayStation do Mikado original (2 MB)",
            Step::Icons => "Gerar os ícones de Xbox / PlayStation",
            Step::Exit => "Preparar o botão Sair do Jogo",
            Step::GetUpdate => "Baixar a versão nova (uns 40 MB)",
            Step::PlaceUpdate => "Colocar os arquivos novos",
        }
    }

    /// the log its commands write to
    fn log(self) -> &'static str {
        match self {
            Step::Game => "build_game.log",
            Step::Translation => "translate.log",
            Step::Icons => "icons.log",
            Step::Exit => "exit.log",
            _ => "install.log",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waiting,
    Running,
    Done,
    Failed,
}

/// the installer running: its steps, the commands of the current one, and how it ended
struct Install {
    steps: Vec<(Step, State)>,
    at: usize,
    /// the step's commands left, each with whether it must succeed (winget says so even when it installed nothing,
    /// so a tool's step is judged by the tool being there after)
    queue: std::collections::VecDeque<(Command, bool)>,
    child: Option<Child>,
    started: Instant,
    step_started: Instant,
    finished: bool,
    error: Option<(String, String)>,
    /// a download running: the file and the size it will have
    download: Option<(PathBuf, u64)>,
    /// the command running must succeed
    must: bool,
    /// a new version of the port is going in, not a choice of the player's
    update: bool,
}

fn translate_tool(root: &Path) -> PathBuf {
    root.join("tools").join("translate").join("target").join("release").join("smt4-translate.exe")
}

/// the tool is there, and not one from before its source changed
fn have_translate_tool(root: &Path) -> bool {
    let changed = |path: PathBuf| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let source = changed(root.join("tools").join("translate").join("src").join("main.rs"));
    changed(translate_tool(root)).is_some_and(|built| source.is_none_or(|source| built >= source))
}

fn bundled_dlss(root: &Path) -> PathBuf {
    root.join("third_party").join("streamline").join("bin").join("x64")
}

fn icon_packs(root: &Path) -> [PathBuf; 2] {
    PACKS.map(|(name, _)| root.join("tools").join("padicons").join("packs").join(name))
}

fn have_icon_packs(root: &Path) -> bool {
    icon_packs(root).iter().all(|pack| pack.is_file())
}

fn have_translation(root: &Path) -> bool {
    translation_title(&root.join("translations").join(TRANSLATION_PT)).is_some()
}

/// Windows' curl, downloading url to a file
fn curl(url: &str, file: &Path) -> Command {
    let mut curl = Command::new(system32("curl.exe"));
    curl.args(["-L", "--fail", "--retry", "3", "--retry-delay", "5", "-o"]).arg(file).arg(url);
    curl
}

/// the original Mikado's download, and where the translation is taken out of it. a short path, for the translation's own
/// are long
fn original_download(root: &Path) -> (PathBuf, PathBuf) {
    (root.join("cache").join("original.zip"), root.join("cache").join("original"))
}

/// a download goes by another name until it's all there and checked
fn unchecked(file: &Path) -> PathBuf {
    file.with_extension("part")
}

/// whether a file is the one with this SHA-256
fn is_the_one(file: &Path, sum: &str) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(file) else { return false };
    let mut hash = sha256::Sha256::new();
    let mut bytes = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut bytes) {
            Ok(0) => return hash.hex() == sum,
            Ok(n) => hash.update(&bytes[..n]),
            Err(_) => return false,
        }
    }
}

/// [MIKADO] T153: the PC's graphics cards, asked once in the background (DLSS needs an NVIDIA RTX)
static GPUS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn detect_gpus() {
    std::thread::spawn(|| {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", "(Get-CimInstance Win32_VideoController).Name -join '; '"]);
        no_window(&mut command);
        let names = command.output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        let _ = GPUS.set(names);
    });
}

/// a check of the installer's list: fine, to be installed, a warning, or what stops the install
#[derive(Clone, Copy, PartialEq)]
enum Check {
    Ok,
    Get,
    Warn,
    Stop,
}

/// [MIKADO] T130: a translation in translations\, its folder laid out for the game (romfs\, code.ips) when it has
/// one, whether the port fitted it to itself already, and its readme
#[derive(Clone)]
struct Translation {
    name: String,
    path: PathBuf,
    title: Option<PathBuf>,
    prepared: bool,
    notes: Option<String>,
}

/// [MIKADO] T130: the translations in translations\
fn scan_translations(root: &Path) -> Vec<Translation> {
    let mut out: Vec<Translation> = std::fs::read_dir(root.join("translations"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let path = e.path();
            let title = translation_title(&path);
            // the list is what the single screen knows its pictures by: one from before there was a list is prepared anew
            let prepared = ["port.txt", "stand_ins.txt"].iter().all(|made| path.join("port").join(made).is_file());
            Translation { name: e.file_name().to_string_lossy().into_owned(), notes: readme(&path), title, prepared, path }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// [MIKADO] T130: the folder of a translation laid out as a Luma3DS mod, as the game finds it (zakuro-core mods.rs)
fn translation_title(dir: &Path) -> Option<PathBuf> {
    if dir.join("romfs").is_dir() {
        return Some(dir.to_owned());
    }
    let mut stack = vec![(dir.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(TITLE_ID)) {
                return Some(path);
            }
            if depth < 6 && path.file_name().is_some_and(|n| n != "port") {
                stack.push((path, depth + 1));
            }
        }
    }
    None
}

/// [MIKADO] T130: a translation's readme, a .txt at its top, as UTF-8 or else Latin-1
fn readme(dir: &Path) -> Option<String> {
    let file = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")))?;
    let bytes = std::fs::read(file).ok()?;
    Some(String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect()))
}

/// [MIKADO] T130: the update's .cia next to the ROM
fn update_cia(rom: &Path) -> Option<PathBuf> {
    std::fs::read_dir(rom.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cia")) && matches!(cia_title(p), Some((0x0004_000E_000E_5C00, _))))
}

/// [MIKADO] T122: the DLLs DLSS loads, from NVIDIA's Streamline SDK (the player's own copy): the four it needs, then
/// one it may use.
const DLSS_DLLS: [&str; 5] = ["sl.interposer.dll", "sl.common.dll", "sl.dlss.dll", "nvngx_dlss.dll", "NvLowLatencyVk.dll"];

// ------------------------------------------------------------------------------------------------ settings

/// the game's settings file, edited in place: keys the launcher doesn't know are kept
struct Settings {
    table: toml::Table,
}

impl Settings {
    fn path(root: &Path) -> PathBuf {
        root.join("config").join("settings.toml")
    }

    fn load(root: &Path) -> Settings {
        let table = std::fs::read_to_string(Settings::path(root)).ok().and_then(|t| t.parse::<toml::Table>().ok()).unwrap_or_default();
        let mut settings = Settings { table };
        settings.fill_defaults();
        settings
    }

    /// the game's defaults for what the file doesn't have yet (third_party/zakuro/crates/zakuro/src/settings.rs)
    fn fill_defaults(&mut self) {
        let d = |t: &mut toml::Table, k: &str, v: toml::Value| {
            t.entry(k.to_owned()).or_insert(v);
        };
        let t = &mut self.table;
        d(t, "language", "english".into());
        d(t, "renderer", "vulkan".into());
        d(t, "hardware_rasterizer", true.into());
        d(t, "resolution", 3.into());
        d(t, "texture_packs", true.into());
        d(t, "fps", "30".into());
        d(t, "fullscreen", false.into());
        d(t, "window", "".into());
        d(t, "vsync", true.into());
        d(t, "button_icons", "auto".into());
        d(t, "small_screen_size", 40.into());
        d(t, "small_screen_place", "bottom_right".into());
        d(t, "scale", 2.into());
        d(t, "layout", "hud".into());
        d(t, "hud_auto", true.into()); // [MIKADO] HUD
        d(t, "hud_panel_size", 45.into());
        d(t, "filter", "smooth".into());
        d(t, "top_shape", "wide16x9".into());
        d(t, "volume", 1.0.into());
        d(t, "mute", false.into());
        d(t, "show_fps", false.into());
        d(t, "upscaler", "off".into());
        d(t, "translation", "".into());
        d(t, "dlss_mode", "quality".into());
        d(t, "dlss_model", "4.5".into());
        if !t.contains_key("keys") {
            t.insert("keys".into(), toml::Value::Table(default_keys()));
        }
        if !t.contains_key("pad") {
            t.insert("pad".into(), toml::Value::Table(default_pad()));
        }
    }

    fn save(&self, root: &Path) -> bool {
        let path = Settings::path(root);
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        toml::to_string(&self.table).ok().is_some_and(|text| std::fs::write(&path, text).is_ok())
    }

    fn str(&self, key: &str) -> String {
        self.table.get(key).and_then(toml::Value::as_str).unwrap_or_default().to_owned()
    }
    fn set_str(&mut self, key: &str, value: &str) {
        self.table.insert(key.to_owned(), value.into());
    }
    fn int(&self, key: &str) -> i64 {
        self.table.get(key).and_then(toml::Value::as_integer).unwrap_or_default()
    }
    fn set_int(&mut self, key: &str, value: i64) {
        self.table.insert(key.to_owned(), value.into());
    }
    fn bool(&self, key: &str) -> bool {
        self.table.get(key).and_then(toml::Value::as_bool).unwrap_or_default()
    }
    fn set_bool(&mut self, key: &str, value: bool) {
        self.table.insert(key.to_owned(), value.into());
    }
    fn float(&self, key: &str) -> f64 {
        self.table.get(key).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))).unwrap_or(1.0)
    }
    fn set_float(&mut self, key: &str, value: f64) {
        self.table.insert(key.to_owned(), value.into());
    }
    fn sub(&self, table: &str, key: &str) -> String {
        self.table.get(table).and_then(|t| t.get(key)).and_then(toml::Value::as_str).unwrap_or("").to_owned()
    }
    fn set_sub(&mut self, table: &str, key: &str, value: &str) {
        if let Some(toml::Value::Table(t)) = self.table.get_mut(table) {
            t.insert(key.to_owned(), value.into());
        }
    }
}

/// the 3DS buttons, their keys in the settings file, their names, and Zakuro's default key and controller button
const BUTTONS: [(&str, &str, &str, Option<&str>); 22] = [
    ("a", "A", "KeyX", Some("East")),
    ("b", "B", "KeyZ", Some("South")),
    ("x", "X", "KeyS", Some("North")),
    ("y", "Y", "KeyA", Some("West")),
    ("l", "L", "KeyQ", Some("LeftTrigger")),
    ("r", "R", "KeyW", Some("RightTrigger")),
    ("zl", "ZL", "Digit1", Some("LeftTrigger2")),
    ("zr", "ZR", "Digit2", Some("RightTrigger2")),
    ("start", "START", "Enter", Some("Start")),
    ("select", "SELECT", "Backspace", Some("Select")),
    ("up", "↑ (direcional)", "ArrowUp", Some("DPadUp")),
    ("down", "↓ (direcional)", "ArrowDown", Some("DPadDown")),
    ("left", "← (direcional)", "ArrowLeft", Some("DPadLeft")),
    ("right", "→ (direcional)", "ArrowRight", Some("DPadRight")),
    ("circle_up", "Circle Pad ↑", "KeyI", None),
    ("circle_down", "Circle Pad ↓", "KeyK", None),
    ("circle_left", "Circle Pad ←", "KeyJ", None),
    ("circle_right", "Circle Pad →", "KeyL", None),
    ("c_up", "C-Stick ↑", "KeyT", None),
    ("c_down", "C-Stick ↓", "KeyG", None),
    ("c_left", "C-Stick ←", "KeyF", None),
    ("c_right", "C-Stick →", "KeyH", None),
];

fn default_keys() -> toml::Table {
    BUTTONS.iter().map(|(k, _, key, _)| (k.to_string(), toml::Value::from(*key))).collect()
}

fn default_pad() -> toml::Table {
    BUTTONS.iter().filter_map(|(k, _, _, pad)| Some((k.to_string(), toml::Value::from((*pad)?)))).collect()
}

/// a controller button's name for people (gilrs names, the settings file's)
fn pad_label(name: &str) -> String {
    match name {
        "South" => "A (Xbox) / × (PS)".into(),
        "East" => "B (Xbox) / ○ (PS)".into(),
        "North" => "Y (Xbox) / △ (PS)".into(),
        "West" => "X (Xbox) / □ (PS)".into(),
        "LeftTrigger" => "LB / L1".into(),
        "RightTrigger" => "RB / R1".into(),
        "LeftTrigger2" => "LT / L2".into(),
        "RightTrigger2" => "RT / R2".into(),
        "Start" => "Start / Options".into(),
        "Select" => "Back / Share".into(),
        "LeftThumb" => "L3".into(),
        "RightThumb" => "R3".into(),
        "Mode" => "Guide / PS".into(),
        "DPadUp" => "D-pad ↑".into(),
        "DPadDown" => "D-pad ↓".into(),
        "DPadLeft" => "D-pad ←".into(),
        "DPadRight" => "D-pad →".into(),
        "" => "-".into(),
        other => other.into(),
    }
}

/// an egui key as winit names it (KeyCode), what the settings file holds
fn winit_name(key: egui::Key) -> Option<String> {
    use egui::Key::*;
    let name = key.name();
    Some(match key {
        A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U | V | W | X | Y | Z => format!("Key{name}"),
        Num0 | Num1 | Num2 | Num3 | Num4 | Num5 | Num6 | Num7 | Num8 | Num9 => format!("Digit{}", &name[name.len() - 1..]),
        F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 => name.to_owned(),
        ArrowUp | ArrowDown | ArrowLeft | ArrowRight | Enter | Backspace | Space | Tab | Escape | Delete | Insert | Home | End
        | PageUp | PageDown => format!("{key:?}"),
        Minus => "Minus".into(),
        Equals => "Equal".into(),
        Comma => "Comma".into(),
        Period => "Period".into(),
        Semicolon => "Semicolon".into(),
        Slash => "Slash".into(),
        Backslash => "Backslash".into(),
        OpenBracket => "BracketLeft".into(),
        CloseBracket => "BracketRight".into(),
        Quote => "Quote".into(),
        Backtick => "Backquote".into(),
        _ => return None,
    })
}

/// a winit key name for people
fn key_label(name: &str) -> String {
    if let Some(letter) = name.strip_prefix("Key") {
        return letter.into();
    }
    if let Some(digit) = name.strip_prefix("Digit") {
        return digit.into();
    }
    match name {
        "ArrowUp" => "↑".into(),
        "ArrowDown" => "↓".into(),
        "ArrowLeft" => "←".into(),
        "ArrowRight" => "→".into(),
        "" => "-".into(),
        other => other.into(),
    }
}

// ------------------------------------------------------------------------------------------------ cheats

/// the cheats file the game reads (save/cheats/<title>.txt), installed from cheats/ when missing
fn cheats_path(root: &Path) -> PathBuf {
    root.join("save").join("cheats").join(format!("{TITLE_ID}.txt"))
}

fn ensure_cheats(root: &Path, settings: &Settings) {
    let path = cheats_path(root);
    if !path.is_file() {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::copy(root.join("cheats").join(format!("{TITLE_ID}.txt")), &path);
        set_widescreen(root, settings);
    }
}

/// the widescreen code goes with the top screen's shape: the game draws wider, the screen shows it that wide
fn set_widescreen(root: &Path, settings: &Settings) {
    let shape = settings.str("top_shape");
    set_cheat(root, "Widescreen 16:9", shape == "wide16x9");
    set_cheat(root, "Widescreen 21:9", shape == "wide21x9");
}

/// the cheats' names, whether each is on, and its description
fn read_cheats(root: &Path) -> Vec<(String, bool, String)> {
    let text = std::fs::read_to_string(cheats_path(root)).unwrap_or_default();
    let mut out: Vec<(String, bool, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            out.push((line[1..line.len() - 1].to_owned(), false, String::new()));
        } else if let Some(last) = out.last_mut() {
            if line == "*citra_enabled" {
                last.1 = true;
            } else if let Some(note) = line.strip_prefix('*') {
                if last.2.is_empty() {
                    last.2 = note.to_owned();
                }
            }
        }
    }
    out
}

/// turns a cheat on or off, the `*citra_enabled` line under its name
fn set_cheat(root: &Path, name: &str, on: bool) {
    let path = cheats_path(root);
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let mut lines: Vec<String> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            inside = &trimmed[1..trimmed.len() - 1] == name;
            lines.push(line.to_owned());
            if inside && on {
                lines.push("*citra_enabled".to_owned());
            }
            continue;
        }
        if inside && trimmed == "*citra_enabled" {
            continue;
        }
        lines.push(line.to_owned());
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let _ = std::fs::write(&path, lines.join(newline) + newline);
}

// ------------------------------------------------------------------------------------------------ the game files

/// a .cia's title id and version, from its title metadata
fn cia_title(path: &Path) -> Option<(u64, u16)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 0x20];
    file.read_exact(&mut header).ok()?;
    let u = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as u64;
    let a = |x: u64| x.div_ceil(64) * 64;
    if u(0) != 0x2020 {
        return None;
    }
    let tmd = a(u(0)) + a(u(8)) + a(u(12));
    let mut sig = [0u8; 4];
    file.seek(SeekFrom::Start(tmd)).ok()?;
    file.read_exact(&mut sig).ok()?;
    let skip = match u32::from_be_bytes(sig) & 0xFFFF {
        3 => 0x240,
        4 => 0x140,
        5 => 0x80,
        _ => return None,
    };
    let mut body = [0u8; 0xA0];
    file.seek(SeekFrom::Start(tmd + skip)).ok()?;
    file.read_exact(&mut body).ok()?;
    Some((u64::from_be_bytes(body[0x4C..0x54].try_into().unwrap()), u16::from_be_bytes(body[0x9C..0x9E].try_into().unwrap())))
}

/// what's next to the ROM: (the v1.2.0 update, DLC)
fn addons(rom: &Path) -> (bool, bool) {
    let mut found = (false, false);
    let Some(dir) = rom.parent() else { return found };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cia")) {
            continue;
        }
        match cia_title(&path) {
            Some((0x0004_000E_000E_5C00, 1056)) => found.0 = true,
            Some((0x0004_008C_000E_5C00, _)) => found.1 = true,
            _ => {}
        }
    }
    found
}

// ------------------------------------------------------------------------------------------------ the launcher

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Graphics,
    Controls,
    Audio,
    Mods,
    Translations,
    Install,
}

#[derive(Clone, Copy, PartialEq)]
enum Capture {
    Key(usize),
    Pad(usize),
}

struct Precompile {
    child: Child,
    then_play: bool,
}

struct Launcher {
    root: PathBuf,
    lang: Lang,
    settings: Settings,
    tab: Tab,
    rom: Option<PathBuf>,
    addons: (bool, bool),
    status: String,
    capture: Option<Capture>,
    gilrs: Option<gilrs::Gilrs>,
    packs: Vec<(String, bool)>,
    cheats: Vec<(String, bool, String)>,
    precompile: Option<Precompile>,
    progress: (usize, usize),
    job: Option<(Child, &'static str, &'static str)>,
    /// [MIKADO] T110: PLAY waits for the icons being remade, then goes on
    play_after_job: bool,
    /// [MIKADO] T130: the translations in translations\
    translations: Vec<Translation>,
    /// [MIKADO] T141: PLAY tried to make the Exit Game button once already (a failure doesn't stop the game)
    exit_tried: bool,
    /// [MIKADO] T150, T153: the ROM's check, the tools found, the installer's choice and the install running
    rom_check: Option<Result<(), &'static str>>,
    tools: Tools,
    choice: usize,
    install: Option<Install>,
    update: update::Update,
    look_for_updates: bool,
    shot: Option<(PathBuf, usize)>,
    frames: u32,
}

impl Launcher {
    fn new(ctx: &egui::Context, shot: Option<(PathBuf, usize)>) -> Launcher {
        let root = root();
        update::mend(&root);
        style(ctx);
        let first_run = !Settings::path(&root).is_file();
        let settings = Settings::load(&root);
        ensure_cheats(&root, &settings);
        let launcher_cfg = launcher_settings(&root);
        let rom = saved_rom(&root);
        let lang = launcher_cfg.as_ref().and_then(|t| t.get("language")?.as_str().map(Lang::from_code)).unwrap_or_else(Lang::of_windows);
        detect_gpus();
        let mut launcher = Launcher {
            settings,
            addons: rom.as_deref().map(addons).unwrap_or_default(),
            rom,
            lang,
            tab: shot.as_ref().map_or(Tab::Graphics, |(_, tab)| [Tab::Graphics, Tab::Controls, Tab::Audio, Tab::Mods, Tab::Translations, Tab::Install][(*tab).min(5)]),
            status: String::new(),
            capture: None,
            gilrs: gilrs::Gilrs::new().ok(),
            packs: Vec::new(),
            cheats: read_cheats(&root),
            precompile: None,
            progress: (0, 0),
            job: None,
            play_after_job: false,
            translations: scan_translations(&root),
            exit_tried: false,
            rom_check: None,
            tools: Tools::find(),
            choice: launcher_cfg.as_ref().and_then(|t| t.get("install_choice")?.as_integer()).map_or(FIRST_CHOICE, |c| (c as usize).min(CHOICES.len() - 1)),
            install: None,
            update: update::Update { outdated: update::outdated(&root), ..Default::default() },
            look_for_updates: launcher_cfg.as_ref().and_then(|t| t.get("check_updates")?.as_bool()).unwrap_or(true),
            shot,
            frames: 0,
            root,
        };
        launcher.scan_packs();
        launcher.rom_check = launcher.rom.as_deref().map(check_rom);
        // [MIKADO] T153: --install <1-9> starts the installer with that choice (the list's order)
        let args: Vec<String> = std::env::args().collect();
        if let Some(n) = args.iter().position(|a| a == "--install").and_then(|i| args.get(i + 1)?.parse::<usize>().ok()) {
            launcher.choice = n.clamp(1, CHOICES.len()) - 1;
            launcher.tab = Tab::Install;
            launcher.start_install();
        }
        if first_run {
            launcher.preset(1);
        }
        if args.iter().any(|a| a == "--finish-update") && launcher.update.outdated {
            launcher.finish_update();
        } else if args.iter().any(|a| a == "--update") {
            launcher.check_updates(ctx, false);
            launcher.poll_update(true);
            if launcher.update.news.is_some() {
                launcher.start_update();
            }
        } else if launcher.shot.is_some() {
            // a picture asks only the address it's given, and waits for it
            if std::env::var_os("MIKADO_UPDATE_URL").is_some() {
                launcher.check_updates(ctx, false);
                launcher.poll_update(true);
            }
        } else if launcher.look_for_updates && update::installed(&launcher.root).is_some() && !launcher.root.join(".git").exists() && launcher.exe().is_file() {
            launcher.check_updates(ctx, false);
        }
        launcher
    }

    fn t(&self, pt: &'static str) -> &'static str {
        self.lang.t(pt)
    }

    fn exe(&self) -> PathBuf {
        self.root.join("target").join("release").join("mikado.exe")
    }

    fn save_launcher(&self) {
        let mut t = toml::Table::new();
        if let Some(rom) = &self.rom {
            t.insert("rom".into(), rom.display().to_string().into());
        }
        t.insert("language".into(), self.lang.code().into());
        t.insert("install_choice".into(), (self.choice as i64).into());
        t.insert("check_updates".into(), self.look_for_updates.into());
        let _ = std::fs::create_dir_all(self.root.join("config"));
        let _ = std::fs::write(self.root.join("config").join("launcher.toml"), toml::to_string(&t).unwrap_or_default());
    }

    fn save(&mut self) -> bool {
        self.save_launcher();
        self.settings.save(&self.root)
    }

    /// the layout picked shows all of the game on one screen, which it can only do without the v1.2.0 update
    fn single_screen(&self) -> bool {
        self.settings.str("layout") == "hud"
    }

    /// the player picks their copy of the game
    fn pick_rom(&mut self, ctx: &egui::Context) {
        let Some(file) = rfd::FileDialog::new().add_filter("3DS", &["3ds", "cci"]).pick_file() else { return };
        self.addons = addons(&file);
        self.rom_check = Some(check_rom(&file));
        if let Some(icon) = game_icon(&file).filter(|_| self.rom_check == Some(Ok(()))) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon.into())));
        }
        self.rom = Some(file);
        self.save_launcher();
    }

    /// 0 more FPS, 1 balanced, 2 more quality
    fn preset(&mut self, which: usize) {
        let s = &mut self.settings;
        // [MIKADO] T100: 720p, 1080p, 4K; at the game's own 30 but for the one for more FPS
        let (resolution, fps) = [(3, "60"), (5, "30"), (9, "30")][which];
        s.set_int("resolution", resolution);
        s.set_str("fps", fps);
        s.set_bool("vsync", true);
        s.set_str("filter", if which == 0 { "smooth" } else { "sharp" });
        s.set_bool("hardware_rasterizer", true);
        s.set_bool("texture_packs", true);
    }

    // ---- mods

    fn textures_dir(&self) -> PathBuf {
        self.root.join("mods").join(TITLE_ID).join("textures")
    }

    fn disabled_dir(&self) -> PathBuf {
        self.root.join("mods").join(TITLE_ID).join("disabled").join("textures")
    }

    fn scan_packs(&mut self) {
        let mut packs = Vec::new();
        for (dir, on) in [(self.textures_dir(), true), (self.disabled_dir(), false)] {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if entry.path().is_dir() {
                    packs.push((entry.file_name().to_string_lossy().into_owned(), on));
                }
            }
        }
        packs.sort();
        self.packs = packs;
    }

    fn toggle_pack(&mut self, name: &str, on: bool) {
        let (from, to) = if on { (self.disabled_dir(), self.textures_dir()) } else { (self.textures_dir(), self.disabled_dir()) };
        let _ = std::fs::create_dir_all(&to);
        // a rename moves the folder, or the junction the HD pack is, never what it points at
        let _ = std::fs::rename(from.join(name), to.join(name));
        self.scan_packs();
    }

    fn icons_installed(&self, style: &str) -> bool {
        std::fs::read_dir(self.root.join("mods").join(TITLE_ID).join("icons").join(style))
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
    }

    // ---- [MIKADO] T110: icons that follow the controller bindings

    fn icons_dir(&self) -> PathBuf {
        self.root.join("mods").join(TITLE_ID).join("icons")
    }

    /// the 3DS buttons' controller buttons, as make_icons.py writes them in
    /// mapping.txt (sorted: a, b, l, r, x, y)
    fn icon_map(&self) -> String {
        let map = ["a", "b", "l", "r", "x", "y"].iter().map(|k| format!("{k}={}", self.settings.sub("pad", k))).collect::<Vec<_>>().join(",");
        // [MIKADO] T130: and the translation they're drawn over too
        match self.active_translation() {
            Some(t) if t.title.is_some() => format!("{map};translation={}", t.name),
            _ => map,
        }
    }

    fn icon_sources(&self) -> Option<(PathBuf, PathBuf)> {
        let dir = self.icons_dir().join("source");
        let (xbox, ps) = (dir.join("xbox.pak"), dir.join("playstation.pak"));
        (xbox.is_file() && ps.is_file()).then_some((xbox, ps))
    }

    /// the icons were made for other bindings than the settings have now
    fn icons_outdated(&self) -> bool {
        let made = std::fs::read_to_string(self.icons_dir().join("mapping.txt")).unwrap_or_default();
        self.icon_sources().is_some() && made.trim() != self.icon_map()
    }

    /// [MIKADO] T153: make_icons.py with the packs and the bindings, its output in build\icons.log
    fn icons_command(&self, xbox: PathBuf, ps: PathBuf) -> Option<Command> {
        let rom = self.rom.clone()?;
        let python = self.tools.python.clone()?;
        let hd = self.hd_dir();
        let _ = std::fs::create_dir_all(self.root.join("build"));
        let log = std::fs::File::create(self.root.join("build").join("icons.log")).ok();
        let mut command = Command::new(python);
        command
            .arg("-I")
            .arg(self.root.join("tools").join("padicons").join("make_icons.py"))
            .arg(rom)
            .arg(if hd.is_dir() { hd.into_os_string() } else { "-".into() })
            .arg(xbox)
            .arg(ps)
            .arg(self.icons_dir())
            .arg("--map")
            .arg(self.icon_map().split(';').next().unwrap_or_default())
            .current_dir(&self.root);
        // [MIKADO] T130: over the translation's textures too
        if let Some(t) = self.active_translation().filter(|t| t.title.is_some()) {
            command.arg("--translation").arg(&t.path);
        }
        if let Some(log) = log {
            if let Ok(err) = log.try_clone() {
                command.stdout(log).stderr(err);
            }
        }
        no_window(&mut command);
        Some(command)
    }

    /// runs make_icons.py with the packs and the bindings
    fn run_icons(&mut self, xbox: PathBuf, ps: PathBuf, ok: &'static str) -> bool {
        match self.icons_command(xbox, ps).map(|mut c| c.spawn()) {
            Some(Ok(child)) => {
                self.job = Some((child, ok, "Falha ao gerar os ícones (veja build\\icons.log)"));
                true
            }
            _ => {
                self.status = self.t("Falha ao gerar os ícones (veja build\\icons.log)").into();
                false
            }
        }
    }

    /// remakes the icons when the bindings changed; whether it started
    fn refresh_icons(&mut self) -> bool {
        if self.job.is_some() || !self.icons_outdated() {
            return false;
        }
        let Some((xbox, ps)) = self.icon_sources() else { return false };
        self.status = self.t("Atualizando os ícones dos botões...").into();
        self.run_icons(xbox, ps, "Ícones atualizados")
    }

    fn install_hd(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title("SMT IV HD").pick_folder() else { return };
        let script = self.root.join("tools").join("install_hd_pack.ps1");
        let child = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(script)
            .arg("-Pack")
            .arg(folder)
            .current_dir(&self.root)
            .spawn();
        match child {
            Ok(child) => self.job = Some((child, "Pacote HD instalado", "Falha ao instalar o pacote HD")),
            Err(_) => self.status = self.t("Falha ao instalar o pacote HD").into(),
        }
    }

    fn make_icons(&mut self) {
        if self.rom.is_none() {
            return;
        }
        let Some(xbox) = rfd::FileDialog::new().set_title("Xbox_UI.pak").add_filter("pak", &["pak"]).pick_file() else { return };
        let Some(ps) = rfd::FileDialog::new().set_title("PS4_UI.pak").add_filter("pak", &["pak"]).pick_file() else { return };
        // [MIKADO] T110: a copy kept, to remake the icons when the bindings
        // change (the player's own download, never shared)
        let source = self.icons_dir().join("source");
        let _ = std::fs::create_dir_all(&source);
        let (xbox_kept, ps_kept) = (source.join("xbox.pak"), source.join("playstation.pak"));
        let kept = std::fs::copy(&xbox, &xbox_kept).is_ok() && std::fs::copy(&ps, &ps_kept).is_ok();
        let (xbox, ps) = if kept { (xbox_kept, ps_kept) } else { (xbox, ps) };
        if self.run_icons(xbox, ps, "Ícones gerados") {
            self.status = self.t("Gerando ícones...").into();
        }
    }

    // ---- precompile and play

    fn seed_count(&self) -> usize {
        let seed = self.root.join("cache").join("zakuro").join("pipelines").join(format!("{TITLE_ID}.seed"));
        std::fs::metadata(seed).map_or(0, |m| m.len() as usize / (37 * 4))
    }

    /// done for this build and this seed: precompile_done.txt holds the program's size and the seed's
    fn precompiled(&self) -> bool {
        let stamp = std::fs::read_to_string(self.root.join("cache").join("precompile_done.txt")).unwrap_or_default();
        stamp.trim() == self.stamp()
    }

    fn stamp(&self) -> String {
        let exe = std::fs::metadata(self.exe()).map_or(0, |m| m.len());
        format!("{exe} {}", self.seed_count())
    }

    fn start_precompile(&mut self, then_play: bool) {
        let Some(rom) = self.rom.clone() else { return };
        self.save();
        let _ = std::fs::remove_file(self.root.join("cache").join("precompile_progress.txt"));
        let mut command = Command::new(self.exe());
        command.arg(rom).arg("--precompile").arg("--mute").current_dir(&self.root);
        self.quiet(&mut command, "precompile.log");
        let child = command.spawn();
        match child {
            Ok(child) => {
                self.progress = (0, self.seed_count());
                self.precompile = Some(Precompile { child, then_play });
                self.status.clear();
            }
            Err(_) => {
                if then_play {
                    self.play_now();
                }
            }
        }
    }

    /// the game without a console window, what it prints in save/<log>
    fn quiet(&self, command: &mut Command, log: &str) {
        no_window(command);
        let _ = std::fs::create_dir_all(self.root.join("save"));
        if let Ok(file) = std::fs::File::create(self.root.join("save").join(log)) {
            if let Ok(copy) = file.try_clone() {
                command.stdout(file).stderr(copy);
            }
        }
    }

    fn poll_precompile(&mut self) -> Option<bool> {
        let pc = self.precompile.as_mut()?;
        if let Ok(text) = std::fs::read_to_string(self.root.join("cache").join("precompile_progress.txt")) {
            let mut parts = text.split_whitespace().filter_map(|n| n.parse().ok());
            if let (Some(done), Some(all)) = (parts.next(), parts.next()) {
                self.progress = (done, all);
            }
        }
        match pc.child.try_wait() {
            Ok(Some(_)) => {
                let then_play = pc.then_play;
                self.precompile = None;
                // the game wrote its own stamp; this one also names the seed it compiled
                let _ = std::fs::write(self.root.join("cache").join("precompile_done.txt"), self.stamp() + "\n");
                self.status = self.t("Shaders pré-compilados").into();
                Some(then_play)
            }
            _ => None,
        }
    }

    fn stop_precompile(&mut self) {
        if let Some(mut pc) = self.precompile.take() {
            let _ = pc.child.kill();
            self.status = self.t("Pré-compilação interrompida (o que já foi feito fica salvo)").into();
            if pc.then_play {
                self.play_now();
            }
        }
    }

    fn play(&mut self) {
        if !self.save() {
            self.status = self.t("Não foi possível salvar config\\settings.toml").into();
            return;
        }
        // [MIKADO] T130: the translation fitted to the port first
        if self.active_translation().is_some_and(|t| t.title.is_some() && !t.prepared) && self.prepare_translation() {
            self.play_after_job = true;
            return;
        }
        // [MIKADO] T141: the Exit Game button for what the game runs with (needs Python, as the icons do; without
        // it the game runs without the button)
        if self.exit_outdated() && !self.exit_tried && self.make_exit() {
            self.exit_tried = true;
            self.play_after_job = true;
            return;
        }
        // [MIKADO] T110: the icons for the bindings first
        if self.refresh_icons() {
            self.play_after_job = true;
            return;
        }
        if self.seed_count() > 0 && !self.precompiled() {
            self.start_precompile(true);
        } else {
            self.play_now();
        }
    }

    fn play_now(&mut self) {
        let Some(rom) = self.rom.clone() else { return };
        let mut command = Command::new(self.exe());
        command.arg(rom).current_dir(&self.root);
        self.quiet(&mut command, "stderr.log");
        match command.spawn() {
            Ok(_) => std::process::exit(0),
            Err(_) => self.status = self.t("Não foi possível iniciar o jogo").into(),
        }
    }

    fn report(&mut self) {
        let files: Vec<&str> = ["save/zakuro.log", "save/zakuro.previous.log", "config/settings.toml"]
            .into_iter()
            .filter(|f| self.root.join(f).is_file())
            .collect();
        let _ = std::fs::create_dir_all(self.root.join("reports"));
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let zip = format!("reports/mikado_report_{stamp}.zip");
        let tar = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32").join("tar.exe");
        let mut command = Command::new(tar);
        command.args(["-a", "-c", "-f", &zip]).args(&files).current_dir(&self.root);
        no_window(&mut command);
        let ok = !files.is_empty() && command.status().is_ok_and(|s| s.success());
        self.status = if ok { format!("{}: {zip}", self.t("Relatório criado")) } else { self.t("Não foi possível criar o relatório").into() };
        if ok {
            let _ = Command::new("explorer").arg(self.root.join("reports")).spawn();
        }
    }

    // ---- input capture

    fn capture_input(&mut self, ctx: &egui::Context) {
        let Some(capture) = self.capture else {
            // keep gilrs's queue short
            if let Some(gilrs) = &mut self.gilrs {
                while gilrs.next_event().is_some() {}
            }
            return;
        };
        let keys: Vec<egui::Key> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
                    _ => None,
                })
                .collect()
        });
        if keys.contains(&egui::Key::Escape) {
            self.capture = None;
            return;
        }
        match capture {
            Capture::Key(i) => {
                if let Some(name) = keys.into_iter().find_map(winit_name) {
                    self.settings.set_sub("keys", BUTTONS[i].0, &name);
                    self.capture = None;
                }
            }
            Capture::Pad(i) => {
                if let Some(gilrs) = &mut self.gilrs {
                    while let Some(event) = gilrs.next_event() {
                        if let gilrs::EventType::ButtonPressed(button, _) = event.event {
                            if button != gilrs::Button::Unknown {
                                self.settings.set_sub("pad", BUTTONS[i].0, &format!("{button:?}"));
                                self.capture = None;
                                break;
                            }
                        }
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    fn controller(&self) -> Option<String> {
        let gilrs = self.gilrs.as_ref()?;
        gilrs.gamepads().find(|(_, pad)| pad.is_connected()).map(|(_, pad)| pad.name().to_owned())
    }

    // ---- tabs

    fn combo(&mut self, ui: &mut egui::Ui, label: &'static str, key: &str, options: &[(&str, &'static str)]) {
        let current = self.settings.str(key);
        let shown = options.iter().find(|(v, _)| *v == current).map_or(current.clone(), |(_, n)| self.t(n).to_owned());
        let mut chosen = None;
        egui::ComboBox::from_label(self.t(label)).width(380.0).selected_text(shown).show_ui(ui, |ui| {
            for (value, name) in options {
                if ui.selectable_label(*value == current, self.lang.t(name)).clicked() {
                    chosen = Some(*value);
                }
            }
        });
        if let Some(value) = chosen {
            self.settings.set_str(key, value);
        }
    }

    fn check(&mut self, ui: &mut egui::Ui, label: &'static str, key: &str) -> egui::Response {
        let mut value = self.settings.bool(key);
        let response = ui.checkbox(&mut value, self.t(label));
        self.settings.set_bool(key, value);
        response
    }

    /// [MIKADO] T122: the DLLs DLSS needs next to the game.
    fn dlss_dlls_missing(&self) -> Vec<&'static str> {
        let dir = self.exe().parent().map(Path::to_path_buf).unwrap_or_default();
        DLSS_DLLS.iter().take(4).copied().filter(|dll| !dir.join(dll).is_file()).collect()
    }

    /// [MIKADO] T122, T153: copies the Streamline DLLs that ship with the port (third_party\streamline\bin\x64) next
    /// to the game.
    fn copy_dlss_dlls(&mut self) {
        let Some(dir) = self.exe().parent().map(Path::to_path_buf) else { return };
        let from = bundled_dlss(&self.root);
        let _ = std::fs::create_dir_all(&dir);
        let copied = DLSS_DLLS.iter().all(|dll| std::fs::copy(from.join(dll), dir.join(dll)).is_ok());
        self.status = if copied { self.t("DLLs do DLSS copiadas") } else { self.t("As DLLs do DLSS não estão em third_party\\streamline\\bin\\x64: baixe o port de novo.") }.into();
    }

    /// [MIKADO] T130: the translation the settings pick, when it's in translations\
    fn active_translation(&self) -> Option<&Translation> {
        let name = self.settings.str("translation");
        self.translations.iter().find(|t| !name.is_empty() && t.name == name)
    }

    // ---- [MIKADO] T153: the installer

    fn installing(&self) -> bool {
        self.install.as_ref().is_some_and(|i| !i.finished)
    }

    fn hd_dir(&self) -> PathBuf {
        self.textures_dir().join("hd")
    }

    /// what the choice needs done, in order, given what's there already
    fn plan(&self, parts: Parts) -> Vec<Step> {
        let mut steps = Vec::new();
        // one built from another version than the files here is to be built again
        let game = self.exe().is_file() && !self.update.outdated;
        let tool = have_translate_tool(&self.root);
        let builds = !game || (parts.translation && !tool);
        if builds && (self.tools.cargo.is_none() || !self.tools.gnu) {
            steps.push(Step::Rust);
        }
        if builds && !self.tools.gcc {
            steps.push(Step::Gcc);
        }
        if !game && !self.tools.git {
            steps.push(Step::Git);
        }
        if parts.extras && self.tools.python.is_none() {
            steps.push(Step::Python);
        }
        if parts.hd && !self.hd_dir().is_dir() && !self.disabled_dir().join("hd").is_dir() {
            steps.push(Step::Hd);
        }
        if !game {
            steps.push(Step::Game);
        }
        if parts.dlss && !self.dlss_dlls_missing().is_empty() {
            steps.push(Step::Dlss);
        }
        if parts.translation {
            if !have_translation(&self.root) {
                steps.push(Step::TranslationFiles);
            }
            if !tool {
                steps.push(Step::TranslateTool);
            }
            steps.push(Step::Translation);
        }
        if parts.extras {
            if !have_icon_packs(&self.root) {
                steps.push(Step::Packs);
            }
            steps.push(Step::Icons);
            steps.push(Step::Exit);
        }
        steps
    }

    /// what the PC has and lacks for the choice: (how it stands, what), to show before installing
    fn checks(&self, parts: Parts) -> Vec<(Check, String)> {
        let t = |pt| self.t(pt).to_owned();
        let mut list = Vec::new();
        let plan = self.plan(parts);
        // the ROM
        match self.rom_check {
            Some(Ok(())) => list.push((Check::Ok, t("ROM válida: Shin Megami Tensei IV (EUA), descriptografada."))),
            Some(Err(why)) => list.push((Check::Stop, t(why))),
            None => list.push((Check::Stop, t("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA)."))),
        }
        if self.rom.is_some() {
            let (update, dlc) = self.addons;
            list.push(match (update, self.single_screen()) {
                (true, true) => (Check::Warn, t(NO_SINGLE_SCREEN)),
                (false, true) => (Check::Ok, t("Sem o update v1.2.0: o jogo roda na v1.0.0, a que a tela única usa.")),
                (true, false) => (Check::Ok, t("Update v1.2.0 encontrado: o port roda o código dele.")),
                (false, false) => (Check::Warn, t("Update não encontrado: coloque o .cia do update v1.2.0 (descriptografado) na pasta da ROM. Sem ele o jogo roda na v1.0.0.")),
            });
            list.push(if dlc {
                (Check::Ok, t("DLC encontrado."))
            } else {
                (Check::Warn, t("DLC não encontrado (opcional): coloque o .cia do DLC na pasta da ROM para ter os conteúdos adicionais."))
            });
        }
        // what the installer itself uses
        let tools_needed = plan.iter().any(|s| matches!(s, Step::Rust | Step::Gcc | Step::Git | Step::Python));
        if tools_needed {
            list.push(if winget().is_some() {
                (Check::Ok, t("winget (instala as ferramentas que faltam)"))
            } else {
                (Check::Stop, t("Falta o winget (\"Instalador de Aplicativo\" da Microsoft Store): instale-o e abra o SMTIV_PC de novo."))
            });
        }
        if plan.iter().any(|s| matches!(s, Step::Hd | Step::TranslationFiles | Step::Packs)) {
            list.push(if system32("curl.exe").is_file() && system32("tar.exe").is_file() {
                (Check::Ok, t("curl e tar do Windows (fazem os downloads)"))
            } else {
                (Check::Stop, t("Faltam o curl e o tar do Windows (Windows 10 1803 ou mais novo)."))
            });
        }
        list.push(if system32("vulkan-1.dll").is_file() {
            (Check::Ok, t("Vulkan (o jogo desenha com ele)"))
        } else {
            (Check::Warn, t("Vulkan não encontrado: atualize o driver da placa de vídeo."))
        });
        // the tools building the game
        let tool = |found: bool, step: Step, name: &str| {
            if found {
                (Check::Ok, format!("{name}: {}", self.t("encontrado")))
            } else if plan.contains(&step) {
                (Check::Get, format!("{name}: {}", self.t("será instalado")))
            } else {
                (Check::Ok, format!("{name}: {}", self.t("não é necessário")))
            }
        };
        list.push(tool(self.tools.cargo.is_some() && self.tools.gnu, Step::Rust, "Rust"));
        list.push(tool(self.tools.gcc, Step::Gcc, "GCC (MSYS2)"));
        list.push(tool(self.tools.git, Step::Git, "Git"));
        if parts.extras {
            list.push(tool(self.tools.python.is_some(), Step::Python, "Python"));
        }
        // the parts
        if parts.hd {
            list.push(if plan.contains(&Step::Hd) {
                (Check::Get, t("Texturas HD: serão baixadas (652 MB)"))
            } else {
                (Check::Ok, t("Texturas HD: já instaladas"))
            });
        }
        if parts.translation {
            list.push(if plan.contains(&Step::TranslationFiles) {
                (Check::Get, t("Tradução PT-BR (Equipe Amala): será baixada do Mikado original (114 MB)"))
            } else {
                (Check::Ok, t("Tradução PT-BR (Equipe Amala): já baixada"))
            });
        }
        if parts.dlss {
            let bundled = DLSS_DLLS.iter().all(|dll| bundled_dlss(&self.root).join(dll).is_file());
            list.push(if bundled || self.dlss_dlls_missing().is_empty() {
                (Check::Ok, t("NVIDIA DLSS (Streamline 2.14.16): incluído no port"))
            } else {
                (Check::Stop, t("As DLLs do DLSS não estão em third_party\\streamline\\bin\\x64: baixe o port de novo."))
            });
            match GPUS.get() {
                Some(names) if names.to_uppercase().contains("RTX") => list.push((Check::Ok, format!("{}: {names}", self.t("Placa de vídeo NVIDIA RTX")))),
                Some(names) => list.push((Check::Warn, format!("{} ({names})", self.t("O DLSS só funciona em placas NVIDIA RTX: nesta o jogo usa a resolução interna")))),
                None => {}
            }
        }
        if parts.extras {
            list.push(if plan.contains(&Step::Packs) {
                (Check::Get, t("Ícones de Xbox / PlayStation: serão baixados do Mikado original (2 MB)"))
            } else {
                (Check::Ok, t("Ícones de Xbox / PlayStation: já baixados"))
            });
        }
        list
    }

    /// the settings and folders the choice decides, before its steps
    fn apply_parts(&mut self, parts: Parts) {
        if parts.hd && !self.hd_dir().is_dir() && self.disabled_dir().join("hd").is_dir() {
            self.toggle_pack("hd", true);
        }
        if !parts.hd && self.hd_dir().is_dir() {
            self.toggle_pack("hd", false);
        }
        self.settings.set_str("translation", if parts.translation { TRANSLATION_PT } else { "" });
        self.settings.set_str("upscaler", if parts.dlss { "dlss" } else { "off" });
        self.settings.set_bool("exit_game", parts.extras);
        self.settings.set_str("button_icons", if parts.extras { "auto" } else { "console" });
        self.settings.set_bool("texture_packs", true);
        self.translations = scan_translations(&self.root);
        self.exit_tried = false;
        self.save();
    }

    fn start_install(&mut self) {
        let parts = CHOICES[self.choice].1;
        self.tools = Tools::find();
        self.apply_parts(parts);
        let steps = self.plan(parts);
        let _ = std::fs::create_dir_all(self.root.join("build"));
        let _ = std::fs::write(self.root.join("build").join("install.log"), format!("SMTIV_PC install: {parts:?}, steps {steps:?}\n"));
        self.status.clear();
        self.begin(steps, false);
    }

    fn begin(&mut self, steps: Vec<Step>, update: bool) {
        self.install = Some(Install {
            steps: steps.into_iter().map(|s| (s, State::Waiting)).collect(),
            at: 0,
            queue: Default::default(),
            child: None,
            started: Instant::now(),
            step_started: Instant::now(),
            finished: false,
            error: None,
            download: None,
            must: false,
            update,
        });
        self.next_step();
    }

    /// a command whose output goes to the step's log, without a console window
    fn logged(&self, mut command: Command, log: &str) -> Command {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("build").join(log));
        if let Ok(file) = file {
            if let Ok(err) = file.try_clone() {
                command.stdout(file).stderr(err);
            }
        }
        command.current_dir(&self.root).env("PATH", tool_path());
        no_window(&mut command);
        command
    }

    fn winget_install(&self, id: &str) -> Command {
        let mut command = Command::new(winget().unwrap_or_else(|| "winget".into()));
        command.args(["install", "-e", "--id", id, "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements"]);
        self.logged(command, "install.log")
    }

    /// the commands a step runs
    fn step_commands(&mut self, step: Step) -> Result<std::collections::VecDeque<(Command, bool)>, String> {
        let mut queue = std::collections::VecDeque::new();
        let log = step.log();
        match step {
            Step::Rust => {
                if self.tools.cargo.is_none() {
                    queue.push_back((self.winget_install("Rustlang.Rustup"), false));
                }
                let rustup = home().join(".cargo").join("bin").join("rustup.exe");
                let mut toolchain = Command::new(&rustup);
                toolchain.args(["toolchain", "install", "stable-x86_64-pc-windows-gnu", "--profile", "minimal"]);
                queue.push_back((self.logged(toolchain, log), true));
                let mut default = Command::new(&rustup);
                default.args(["default", "stable-x86_64-pc-windows-gnu"]);
                queue.push_back((self.logged(default, log), true));
            }
            Step::Gcc => {
                let bash = Path::new(r"C:\msys64\usr\bin\bash.exe");
                if !bash.is_file() {
                    queue.push_back((self.winget_install("MSYS2.MSYS2"), false));
                }
                let mut pacman = Command::new(bash);
                pacman.args(["-lc", "pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-gcc"]);
                queue.push_back((self.logged(pacman, log), false));
            }
            Step::Git => queue.push_back((self.winget_install("Git.Git"), false)),
            Step::Python => queue.push_back((self.winget_install("Python.Python.3.12"), false)),
            Step::Hd => {
                let downloads = self.root.join("cache").join("downloads");
                let _ = std::fs::remove_dir_all(downloads.join("hd"));
                std::fs::create_dir_all(downloads.join("hd")).map_err(|e| e.to_string())?;
                let zip = downloads.join("hd.zip");
                queue.push_back((self.logged(curl(HD_URL, &zip), log), true));
                let mut tar = Command::new(system32("tar.exe"));
                tar.arg("-xf").arg(&zip).arg("-C").arg(downloads.join("hd"));
                queue.push_back((self.logged(tar, log), true));
                if let Some(install) = &mut self.install {
                    install.download = Some((zip, HD_SIZE));
                }
            }
            Step::Game => {
                let rom = self.rom.clone().ok_or("sem ROM")?;
                update::before_build(&self.root)?;
                let cargo = Tools::find().cargo.ok_or("cargo não encontrado")?;
                let _ = std::fs::write(self.root.join("build").join(log), "");
                let mut build = Command::new(cargo);
                build.arg("build-game").arg(rom);
                queue.push_back((self.logged(build, log), true));
            }
            Step::Dlss => {}
            Step::TranslationFiles => {
                let (zip, extracted) = original_download(&self.root);
                let _ = std::fs::remove_dir_all(&extracted);
                std::fs::create_dir_all(&extracted).map_err(|e| e.to_string())?;
                queue.push_back((self.logged(curl(ORIGINAL_URL, &zip), log), true));
                let mut tar = Command::new(system32("tar.exe"));
                tar.arg("-xf").arg(&zip).arg("-C").arg(&extracted).args(["--strip-components", "2"]).arg(format!("Mikado/translations/{TRANSLATION_PT}"));
                queue.push_back((self.logged(tar, log), true));
                if let Some(install) = &mut self.install {
                    install.download = Some((zip, ORIGINAL_SIZE));
                }
            }
            Step::Packs => {
                for (file, (name, _)) in icon_packs(&self.root).iter().zip(PACKS) {
                    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
                    queue.push_back((self.logged(curl(&format!("{PACKS_URL}{name}"), &unchecked(file)), log), true));
                }
            }
            Step::TranslateTool => {
                let cargo = Tools::find().cargo.ok_or("cargo não encontrado")?;
                let mut build = Command::new(cargo);
                build.args(["build", "--release", "--manifest-path"]).arg(self.root.join("tools").join("translate").join("Cargo.toml"));
                queue.push_back((self.logged(build, log), true));
            }
            Step::Translation => {
                self.translations = scan_translations(&self.root);
                queue.push_back((self.translation_command().ok_or("a tradução PT-BR não foi encontrada")?, true));
            }
            Step::Icons => {
                let [xbox, ps] = icon_packs(&self.root);
                let source = self.icons_dir().join("source");
                std::fs::create_dir_all(&source).map_err(|e| e.to_string())?;
                std::fs::copy(&xbox, source.join("xbox.pak")).map_err(|e| e.to_string())?;
                std::fs::copy(&ps, source.join("playstation.pak")).map_err(|e| e.to_string())?;
                let command = self.icons_command(source.join("xbox.pak"), source.join("playstation.pak")).ok_or("sem ROM ou sem Python")?;
                queue.push_back((command, true));
            }
            Step::Exit => {
                let _ = std::fs::remove_file(self.exit_dir().join("made.txt"));
                queue.push_back((self.exit_command().ok_or("sem ROM ou sem Python")?, true));
            }
            Step::GetUpdate => queue.extend(self.get_update()?.into_iter().map(|c| (c, true))),
            Step::PlaceUpdate => queue.push_back((self.open_update()?, true)),
        }
        Ok(queue)
    }

    /// whether a step did what it's for, after its commands
    fn finish_step(&mut self, step: Step) -> Result<(), String> {
        self.tools = Tools::find();
        let lang = self.lang;
        let failed = |what: &'static str| -> Result<(), String> { Err(lang.t(what).to_owned()) };
        match step {
            Step::Rust if !(self.tools.cargo.is_some() && self.tools.gnu) => failed("O Rust não foi instalado."),
            Step::Gcc if !self.tools.gcc => failed("O compilador C (GCC) não foi instalado."),
            Step::Git if !self.tools.git => failed("O Git não foi instalado."),
            Step::Python if self.tools.python.is_none() => failed("O Python não foi instalado."),
            Step::Hd => {
                let downloads = self.root.join("cache").join("downloads");
                let extracted = downloads.join("hd");
                // the pack's folder: the zip's one folder, else what it held
                let mut dirs: Vec<PathBuf> = std::fs::read_dir(&extracted).into_iter().flatten().flatten().map(|e| e.path()).collect();
                let pack = if dirs.len() == 1 && dirs[0].is_dir() { dirs.remove(0) } else { extracted.clone() };
                std::fs::create_dir_all(self.textures_dir()).map_err(|e| e.to_string())?;
                std::fs::rename(&pack, self.hd_dir()).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(downloads.join("hd.zip"));
                let _ = std::fs::remove_dir_all(&extracted);
                self.scan_packs();
                Ok(())
            }
            Step::Game if !self.exe().is_file() => {
                let (line, hint) = build_failure(&self.root);
                Err(format!("{} {line}", self.t(hint)))
            }
            Step::Game if update::outdated(&self.root) => failed("O jogo não foi compilado de novo."),
            Step::GetUpdate => self.got_update(),
            Step::PlaceUpdate => self.place_update(),
            Step::Dlss => {
                let dir = self.exe().parent().map(Path::to_path_buf).unwrap_or_default();
                for dll in DLSS_DLLS {
                    std::fs::copy(bundled_dlss(&self.root).join(dll), dir.join(dll)).map_err(|e| format!("{dll}: {e}"))?;
                }
                Ok(())
            }
            Step::TranslationFiles => {
                let (zip, extracted) = original_download(&self.root);
                let to = self.root.join("translations");
                let moved = is_the_one(&zip, ORIGINAL_SUM) && std::fs::create_dir_all(&to).is_ok() && std::fs::rename(extracted.join(TRANSLATION_PT), to.join(TRANSLATION_PT)).is_ok();
                let _ = std::fs::remove_file(&zip);
                let _ = std::fs::remove_dir_all(&extracted);
                if moved { Ok(()) } else { failed(BAD_DOWNLOAD) }
            }
            Step::Packs => {
                for (file, (_, sum)) in icon_packs(&self.root).iter().zip(PACKS) {
                    let part = unchecked(file);
                    if !(is_the_one(&part, sum) && std::fs::rename(&part, file).is_ok()) {
                        let _ = std::fs::remove_file(&part);
                        return failed(BAD_DOWNLOAD);
                    }
                }
                Ok(())
            }
            Step::TranslateTool if !translate_tool(&self.root).is_file() => failed("A ferramenta de traduções não compilou (veja build\\install.log)."),
            Step::Translation => {
                self.translations = scan_translations(&self.root);
                if self.active_translation().is_some_and(|t| t.prepared) { Ok(()) } else { failed("Falha ao preparar a tradução (veja build\\translate.log)") }
            }
            Step::Icons if !(self.icons_installed("xbox") && self.icons_installed("playstation")) => failed("Falha ao gerar os ícones (veja build\\icons.log)"),
            Step::Exit if !self.exit_dir().join("made.txt").is_file() => failed("Falha ao preparar o botão Sair do Jogo (veja build\\exit.log)"),
            _ => Ok(()),
        }
    }

    /// starts the step at the installer's place, or ends the install when there's none left
    fn next_step(&mut self) {
        let Some(install) = &self.install else { return };
        let at = install.at;
        let Some(&(step, _)) = install.steps.get(at) else {
            self.end_install(None);
            return;
        };
        let commands = self.step_commands(step);
        let install = self.install.as_mut().unwrap();
        install.steps[at].1 = State::Running;
        install.step_started = Instant::now();
        match commands {
            Ok(queue) => {
                install.queue = queue;
                self.next_command();
            }
            Err(why) => self.end_install(Some((self.t(step.name()).to_owned(), why))),
        }
    }

    /// starts the step's next command, or judges the step when they're all done
    fn next_command(&mut self) {
        let Some(install) = &mut self.install else { return };
        let step = install.steps[install.at].0;
        let next = install.queue.pop_front();
        match next {
            Some((mut command, must)) => match command.spawn() {
                Ok(child) => {
                    let install = self.install.as_mut().unwrap();
                    install.child = Some(child);
                    install.must = must;
                }
                Err(error) if must => {
                    let what = self.t(step.name()).to_owned();
                    self.end_install(Some((what, error.to_string())));
                }
                Err(_) => self.next_command(),
            },
            None => {
                self.install.as_mut().unwrap().download = None;
                match self.finish_step(step) {
                    Ok(()) => {
                        let install = self.install.as_mut().unwrap();
                        install.steps[install.at].1 = State::Done;
                        install.at += 1;
                        self.next_step();
                    }
                    Err(why) => {
                        let what = self.t(step.name()).to_owned();
                        self.end_install(Some((what, why)));
                    }
                }
            }
        }
    }

    /// the command running: when it ends, the next one, or the install stops if it had to succeed
    fn poll_install(&mut self) {
        let Some(install) = &mut self.install else { return };
        let Some(child) = &mut install.child else { return };
        let Ok(Some(status)) = child.try_wait() else { return };
        install.child = None;
        if install.must && !status.success() {
            let step = install.steps[install.at].0;
            let what = self.t(step.name()).to_owned();
            let see_log = format!("{} {}", self.t("Veja o log:"), Path::new("build").join(step.log()).display());
            let why = match step {
                Step::Game => {
                    let (line, hint) = build_failure(&self.root);
                    format!("{} {line}", self.t(hint))
                }
                Step::Hd | Step::GetUpdate => format!("{} {see_log}", self.t(NO_DOWNLOAD)),
                Step::Packs | Step::TranslationFiles => format!("{} {}", self.t(NO_DOWNLOAD), self.t(BY_HAND)),
                _ => see_log,
            };
            self.end_install(Some((what, why)));
            return;
        }
        self.next_command();
    }

    fn end_install(&mut self, error: Option<(String, String)>) {
        let Some(install) = &mut self.install else { return };
        if error.is_some() {
            if let Some(step) = install.steps.get_mut(install.at) {
                step.1 = State::Failed;
            }
        }
        install.finished = true;
        install.child = None;
        install.download = None;
        // the reason too: the steps can be further down than the window shows
        let updating = install.update;
        let back = update::after_build(&self.root, error.is_none());
        self.update.outdated = update::outdated(&self.root);
        self.status = match &error {
            None if updating => self.t("Atualização concluída! Clique em JOGAR.").into(),
            None => self.t("Instalação concluída! Ajuste o que quiser nas abas e clique em JOGAR.").into(),
            Some((_, why)) => format!("{} {why}", self.t(if updating { "A atualização parou." } else { "A instalação parou." })).trim_end().into(),
        };
        if back {
            self.status = format!("{} {}", self.status, self.t("A versão de antes voltou e funciona como antes."));
        }
        if let Some(install) = &mut self.install {
            install.error = error;
        }
        self.translations = scan_translations(&self.root);
        self.scan_packs();
        self.save();
    }

    fn cancel_install(&mut self) {
        let Some(install) = &mut self.install else { return };
        if let Some(mut child) = install.child.take() {
            // the command and what it started (cargo, the recompiler, gcc)
            let mut kill = Command::new("taskkill");
            kill.args(["/T", "/F", "/PID"]).arg(child.id().to_string());
            no_window(&mut kill);
            let _ = kill.status();
            let _ = child.wait();
        }
        let what = self.t("Instalação cancelada").to_owned();
        self.end_install(Some((what, String::new())));
    }

    fn show_steps(&self, ui: &mut egui::Ui, steps: &[(Step, State)]) {
        for (step, state) in steps {
            let (mark, color) = match state {
                State::Waiting => ("○", Color32::from_rgb(150, 156, 168)),
                State::Running => ("➜", Color32::WHITE),
                State::Done => ("✔", ACCENT),
                State::Failed => ("✖", BAD),
            };
            ui.label(RichText::new(format!("{mark}  {}", self.t(step.name()))).color(color));
        }
        ui.add_space(4.0);
    }

    /// the step running, how far it is, and its buttons
    fn show_progress(&mut self, ui: &mut egui::Ui) {
        let install = self.install.as_ref().unwrap();
        let step = install.steps.get(install.at).map(|s| s.0);
        let elapsed = install.step_started.elapsed().as_secs();
        let (fraction, text) = match (step, &install.download) {
            (_, Some((file, size))) => {
                let got = std::fs::metadata(file).map_or(0, |m| m.len());
                if got >= *size {
                    (1.0, self.t("Extraindo...").to_owned())
                } else {
                    (got as f32 / *size as f32, format!("{} {} / {} MB", self.t("Baixando"), got >> 20, size >> 20))
                }
            }
            (Some(Step::Game), None) => {
                let (n, name) = game_stage(&self.root);
                (n as f32 / BUILD_STEPS as f32, format!("{} {n}/{BUILD_STEPS}: {}", self.t("Compilando"), self.t(name)))
            }
            (Some(step), None) => ((install.at as f32 + 0.5) / install.steps.len().max(1) as f32, self.t(step.name()).to_owned()),
            (None, None) => (1.0, String::new()),
        };
        let total = install.started.elapsed().as_secs();
        let label = format!("{text}  ({:02}:{:02}, {} {:02}:{:02})", elapsed / 60, elapsed % 60, self.t("total"), total / 60, total % 60);
        ui.add(egui::ProgressBar::new(fraction).text(label).desired_width(ui.available_width()));
        let log = self.root.join("build").join(step.map_or("install.log", Step::log));
        ui.horizontal(|ui| {
            if ui.button(self.t("Cancelar")).clicked() {
                self.cancel_install();
            }
            if ui.button(self.t("Abrir o log")).clicked() {
                open_log(&log);
            }
        });
        ui.label(RichText::new(self.t("O Windows pode pedir permissão para instalar as ferramentas. O PC pode ficar lento enquanto o jogo compila.")).weak());
    }

    /// [MIKADO] T153: the installer: what to install, the game, the PC's check, the steps
    fn tab_install(&mut self, ui: &mut egui::Ui) {
        let running = self.installing();
        // a new version of the port going in: only how it's going
        if running && self.install.as_ref().is_some_and(|i| i.update) {
            section(ui, self.t("Atualizando"));
            let steps = self.install.as_ref().map(|i| i.steps.clone()).unwrap_or_default();
            self.show_steps(ui, &steps);
            self.show_progress(ui);
            return;
        }
        section(ui, self.t("1. O que instalar"));
        ui.add_enabled_ui(!running, |ui| {
            // two columns: the game alone and with each part on the left, the combinations on the right
            egui::Grid::new("install_choices").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                for row in 0..CHOICES.len().div_ceil(2) {
                    for i in [row, row + CHOICES.len().div_ceil(2)] {
                        if let Some((label, _)) = CHOICES.get(i) {
                            ui.radio_value(&mut self.choice, i, self.lang.t(label));
                        }
                    }
                    ui.end_row();
                }
            });
        });
        let parts = CHOICES[self.choice].1;

        section(ui, self.t("2. O jogo"));
        ui.label(RichText::new(self.t("O jogo é compilado no seu PC a partir da sua cópia, uma ROM .3ds descriptografada. O DLC (.cia) pode ficar na mesma pasta. Deixe o update v1.2.0 fora dela: a tela única usa o jogo sem ele.")).weak());
        ui.horizontal(|ui| {
            match &self.rom {
                Some(rom) => ui.label(RichText::new(rom.display().to_string()).color(ACCENT)),
                None => ui.colored_label(WARN, self.t("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA).")),
            };
            if ui.add_enabled(!running, egui::Button::new(self.t("Escolher ROM..."))).clicked() {
                self.pick_rom(ui.ctx());
            }
        });

        section(ui, self.t("3. Verificação do PC"));
        let checks = self.checks(parts);
        for (check, text) in &checks {
            let (mark, color) = match check {
                Check::Ok => ("✔", ACCENT),
                Check::Get => ("⬇", Color32::from_rgb(170, 200, 255)),
                Check::Warn => ("!", WARN),
                Check::Stop => ("✖", BAD),
            };
            ui.label(RichText::new(format!("{mark}  {text}")).color(color));
        }
        if ui.add_enabled(!running, egui::Button::new(self.t("Verificar de novo"))).clicked() {
            self.tools = Tools::find();
            if let Some(rom) = &self.rom {
                self.addons = addons(rom);
                self.rom_check = Some(check_rom(rom));
            }
        }

        section(ui, self.t("4. Instalar"));
        let steps: Vec<(Step, State)> = match &self.install {
            Some(install) if running || install.error.is_some() => install.steps.clone(),
            _ => self.plan(parts).into_iter().map(|s| (s, State::Waiting)).collect(),
        };
        if steps.is_empty() {
            ui.label(RichText::new(self.t("Tudo o que essa opção usa já está instalado: Instalar só aplica a escolha.")).weak());
        }
        self.show_steps(ui, &steps);
        if running {
            self.show_progress(ui);
        } else {
            let blocked = checks.iter().any(|(c, _)| *c == Check::Stop);
            let button = egui::Button::new(RichText::new(self.t("Instalar")).size(18.0).strong().color(Color32::WHITE))
                .fill(Color32::from_rgb(38, 140, 77))
                .min_size(egui::vec2(220.0, 38.0));
            if ui.add_enabled(!blocked, button).clicked() {
                self.start_install();
            }
            if blocked {
                ui.label(RichText::new(self.t("Resolva os itens marcados com ✖ para instalar.")).color(WARN));
            }
        }
        if let Some((what, why)) = self.install.as_ref().and_then(|i| i.error.clone()) {
            ui.add_space(4.0);
            ui.colored_label(BAD, format!("{}: {what}", self.t("A instalação parou em")));
            if !why.is_empty() {
                ui.label(RichText::new(why).color(WARN));
            }
            if ui.button(self.t("Abrir o log")).clicked() {
                open_log(&self.root.join("build").join("install.log"));
            }
        }

        self.update_section(ui);
        section(ui, self.t("Créditos"));
        egui::CollapsingHeader::new(self.t("Créditos e licenças")).show(ui, |ui| {
            for line in CREDITS {
                ui.label(RichText::new(self.lang.t(line)).size(13.5));
            }
        });
    }

    /// [MIKADO] T141: where make_exit.py puts the Burroughs menu's Exit Game button for the game, or for the
    /// translation picked (the folder the game's runtime reads, zakuro-core mods.rs port_assets)
    fn exit_dir(&self) -> PathBuf {
        let name = self.active_translation().filter(|t| t.title.is_some()).map_or_else(|| "en".to_owned(), |t| t.name.clone());
        self.root.join("cache").join("port_assets").join(name)
    }

    /// [MIKADO] T141: the Exit Game button isn't made for what the game runs with, or the translation was prepared
    /// again since
    fn exit_outdated(&self) -> bool {
        let made = self.exit_dir().join("made.txt");
        let Ok(made_at) = std::fs::metadata(&made).and_then(|m| m.modified()) else { return true };
        match self.active_translation().filter(|t| t.title.is_some()) {
            Some(t) => std::fs::metadata(t.path.join("port").join("port.txt")).and_then(|m| m.modified()).is_ok_and(|at| at > made_at),
            None => false,
        }
    }

    /// [MIKADO] T153: make_exit.py for what the game runs with, its output in build\exit.log
    fn exit_command(&self) -> Option<Command> {
        let rom = self.rom.clone()?;
        let python = self.tools.python.clone()?;
        let translation = self.active_translation().filter(|t| t.title.is_some()).map_or_else(|| "-".into(), |t| t.path.clone().into_os_string());
        let _ = std::fs::create_dir_all(self.root.join("build"));
        let log = std::fs::File::create(self.root.join("build").join("exit.log")).ok();
        let mut command = Command::new(python);
        command
            .arg("-I")
            .arg(self.root.join("tools").join("padicons").join("make_exit.py"))
            .arg(rom)
            .arg(self.textures_dir())
            .arg(translation)
            .arg(self.exit_dir())
            .current_dir(&self.root);
        if let Some(log) = log {
            if let Ok(err) = log.try_clone() {
                command.stdout(log).stderr(err);
            }
        }
        no_window(&mut command);
        Some(command)
    }

    /// [MIKADO] T141: makes the Exit Game button with make_exit.py (the command, its sprites, its icon and label
    /// drawn into the atlas and its HD picture); whether it started
    fn make_exit(&mut self) -> bool {
        if self.job.is_some() {
            return false;
        }
        match self.exit_command().map(|mut c| c.spawn()) {
            Some(Ok(child)) => {
                self.status = self.t("Preparando o botão Sair do Jogo...").into();
                self.job = Some((child, "Botão Sair do Jogo pronto", "Falha ao preparar o botão Sair do Jogo (veja build\\exit.log)"));
                true
            }
            _ => false,
        }
    }

    /// [MIKADO] T153: smt4-translate for the picked translation, its output in build\translate.log
    fn translation_command(&self) -> Option<Command> {
        let t = self.active_translation()?.clone();
        let rom = self.rom.clone()?;
        let tool = translate_tool(&self.root);
        if !tool.is_file() {
            return None;
        }
        let update = update_cia(&rom).map_or_else(|| "-".into(), PathBuf::into_os_string);
        let _ = std::fs::create_dir_all(self.root.join("build"));
        let log = std::fs::File::create(self.root.join("build").join("translate.log")).ok();
        let mut command = Command::new(tool);
        command.arg("build").arg(rom).arg(update).arg(&t.path).arg(self.textures_dir()).arg(t.path.join("port")).current_dir(&self.root);
        if let Some(log) = log {
            if let Ok(err) = log.try_clone() {
                command.stdout(log).stderr(err);
            }
        }
        no_window(&mut command);
        Some(command)
    }

    /// [MIKADO] T130: fits the picked translation to the port with smt4-translate (its code.ips moved onto the
    /// update's code, its textures redrawn over the HD pack); whether it started
    fn prepare_translation(&mut self) -> bool {
        if self.job.is_some() || self.active_translation().is_none() || self.rom.is_none() {
            return false;
        }
        if !have_translate_tool(&self.root) {
            self.status = self.t("Falta a ferramenta de tradução: instale uma opção com Tradução na aba Instalação.").into();
            return false;
        }
        match self.translation_command().map(|mut c| c.spawn()) {
            Some(Ok(child)) => {
                self.status = self.t("Preparando a tradução...").into();
                self.job = Some((child, "Tradução preparada", "Falha ao preparar a tradução (veja build\\translate.log)"));
                true
            }
            _ => {
                self.status = self.t("Falha ao preparar a tradução (veja build\\translate.log)").into();
                false
            }
        }
    }

    /// [MIKADO] T130: copies a translation's folder the player picks into translations\
    fn install_translation(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title("Tradução / Translation").pick_folder() else { return };
        let Some(name) = folder.file_name().map(|n| n.to_owned()) else { return };
        let dir = self.root.join("translations");
        let _ = std::fs::create_dir_all(&dir);
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-Command", "Copy-Item -LiteralPath $args[0] -Destination $args[1] -Recurse -Force"])
            .arg(&folder)
            .arg(dir.join(&name));
        no_window(&mut command);
        match command.spawn() {
            Ok(child) => {
                self.settings.set_str("translation", &name.to_string_lossy());
                self.status = self.t("Copiando a tradução...").into();
                self.job = Some((child, "Tradução instalada", "Falha ao instalar a tradução"));
            }
            Err(_) => self.status = self.t("Falha ao instalar a tradução").into(),
        }
    }

    fn tab_translations(&mut self, ui: &mut egui::Ui) {
        section(ui, self.t("Tradução do jogo"));
        ui.label(RichText::new(self.t("Cada pasta em translations\\ é uma tradução no formato do Luma3DS (romfs\\ e code.ips, como em luma\\titles\\00040000000E5C00), em qualquer profundidade.")).weak());
        ui.horizontal(|ui| {
            if ui.button(self.t("Abrir pasta de traduções")).clicked() {
                let dir = self.root.join("translations");
                let _ = std::fs::create_dir_all(&dir);
                let _ = Command::new("explorer").arg(dir).spawn();
            }
            if ui.add_enabled(self.job.is_none(), egui::Button::new(self.t("Instalar tradução..."))).clicked() {
                self.install_translation();
            }
            if ui.button(self.t("Atualizar lista")).clicked() {
                self.translations = scan_translations(&self.root);
            }
        });
        ui.add_space(4.0);
        let mut chosen = self.settings.str("translation");
        ui.radio_value(&mut chosen, String::new(), self.t("Nenhuma (inglês original)"));
        for t in &self.translations {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(t.title.is_some(), |ui| {
                    ui.radio_value(&mut chosen, t.name.clone(), &t.name);
                });
                let (text, color) = match (&t.title, t.prepared) {
                    (None, _) => ("não é uma tradução de SMT IV (sem romfs\\)", WARN),
                    (Some(_), true) => ("pronta", ACCENT),
                    (Some(_), false) => ("precisa ser preparada (o JOGAR faz isso)", WARN),
                };
                ui.label(RichText::new(self.lang.t(text)).color(color));
            });
        }
        if self.translations.is_empty() {
            ui.label(RichText::new(self.t("Nenhuma tradução em translations\\.")).weak());
        }
        self.settings.set_str("translation", &chosen);
        if let Some(t) = self.active_translation().cloned() {
            ui.add_space(4.0);
            let label = if t.prepared { "Preparar de novo" } else { "Preparar" };
            let can = self.job.is_none() && self.rom.is_some() && t.title.is_some();
            if ui.add_enabled(can, egui::Button::new(self.t(label))).clicked() {
                self.prepare_translation();
            }
            ui.label(RichText::new(self.t("Preparar adapta a tradução ao port: o code.ips dela, feito para o jogo sem update (v1.0.0), é movido para o código do update v1.2.0, e as texturas traduzidas são redesenhadas sobre o pacote HD (arte em HD, texto traduzido ampliado; fontes letra por letra). Os ícones de Xbox / PlayStation são refeitos sobre elas.")).weak());
            if let Some(notes) = &t.notes {
                egui::CollapsingHeader::new(self.t("Créditos e notas da tradução")).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.label(RichText::new(notes).monospace().size(12.0));
                    });
                });
            }
        }
    }

    fn tab_graphics(&mut self, ui: &mut egui::Ui) {
        section(ui, self.t("Ajuste rápido"));
        ui.horizontal(|ui| {
            for (i, name) in ["Mais FPS", "Equilibrado (recomendado)", "Mais qualidade"].into_iter().enumerate() {
                if ui.add_sized([210.0, 30.0], egui::Button::new(self.t(name))).clicked() {
                    self.preset(i);
                }
            }
        });
        let res = self.settings.int("resolution").clamp(1, 9);
        let wide = match self.settings.str("top_shape").as_str() {
            "wide16x9" => 427,
            "wide21x9" => 560,
            _ => 400,
        };
        // [MIKADO] T122: with DLSS the render size is the mode's share of the screen
        let render = if self.settings.str("upscaler") == "dlss" {
            let mode = match self.settings.str("dlss_mode").as_str() {
                "dlaa" => "DLAA",
                "balanced" => "Balanced",
                "performance" => "Performance",
                _ => "Quality",
            };
            format!("DLSS {} {mode}", self.settings.str("dlss_model"))
        } else {
            format!("{} x {}", wide * res, 240 * res)
        };
        ui.label(
            RichText::new(format!(
                "{}: {}    ·    FPS: {}    ·    V-Sync: {}",
                self.t("Resolução de render"),
                render,
                self.settings.str("fps"),
                if self.settings.bool("vsync") { "on" } else { "off" }
            ))
            .color(ACCENT),
        );

        section(ui, self.t("Imagem"));
        self.check(ui, "Tela cheia", "fullscreen");
        if !self.settings.bool("fullscreen") {
            // [MIKADO] T100: a size of its own, or the screens' size times the scale
            let sizes: [(&str, &'static str); 5] = [
                ("", "Automático (tamanho das telas x escala)"),
                ("1280x720", "720p (1280x720)"),
                ("1920x1080", "1080p (1920x1080)"),
                ("2560x1440", "1440p (2560x1440)"),
                ("3840x2160", "4K (3840x2160)"),
            ];
            self.combo(ui, "Tamanho da janela", "window", &sizes);
            if self.settings.str("window").is_empty() {
                let mut scale = self.settings.int("scale").clamp(1, 6) as u32;
                ui.add(egui::Slider::new(&mut scale, 1..=6).text(self.t("Escala da janela")).suffix("x"));
                self.settings.set_int("scale", scale as i64);
            }
        }
        // [MIKADO] T100: named resolutions, each the whole multiple of the
        // 3DS's 400x240 nearest to it
        let res = self.settings.int("resolution").clamp(1, 9) as u32;
        let named: [(u32, &str); 4] = [(3, "720p"), (5, "1080p"), (6, "1440p"), (9, "4K")];
        let name_of = |r: u32| -> String {
            match named.iter().find(|(n, _)| *n == r) {
                Some((_, name)) => format!("{name}  ({}x{}, {r}x)", 400 * r, 240 * r),
                None => format!("{}: {r}x  ({}x{})", self.t("Personalizada"), 400 * r, 240 * r),
            }
        };
        let mut chosen = res;
        egui::ComboBox::from_label(self.t("Resolução interna")).width(380.0).selected_text(name_of(res)).show_ui(ui, |ui| {
            for (r, _) in named {
                ui.selectable_value(&mut chosen, r, name_of(r));
            }
            if !named.iter().any(|(n, _)| *n == res) {
                ui.selectable_value(&mut chosen, res, name_of(res));
            }
        })
        .response
        .on_hover_text(self.t("O 3DS desenha a tela de cima em 400x240. Mais resolução: imagem mais nítida e mais carga para a GPU."));
        let mut custom = chosen;
        ui.add(egui::Slider::new(&mut custom, 1..=9).text(self.t("Multiplicador")).suffix("x"));
        self.settings.set_int("resolution", custom as i64);
        if custom == 5 {
            ui.label(RichText::new(format!("1080p: {}", self.t("renderiza um pouco acima de 1080 e reduz para a tela (supersampling): o 3DS só escala por números inteiros"))).weak());
        }
        ui.label(RichText::new(format!("{} {}x{}", self.t("com o widescreen 16:9:"), 427 * custom, 240 * custom)).weak());
        self.combo(ui, "Filtro", "filter", &[("smooth", "Suave"), ("sharp", "Nítido"), ("pixels", "Pixels")]);
        self.dlss_section(ui);
        let before = self.settings.str("top_shape");
        self.combo(
            ui,
            "Formato da tela de cima",
            "top_shape",
            &[("console", "5:3 (original do 3DS)"), ("wide16x9", "16:9 (widescreen, mais visão nas laterais)"), ("wide21x9", "21:9 (ultrawide)")],
        );
        let after = self.settings.str("top_shape");
        if before != after {
            set_widescreen(&self.root, &self.settings);
            self.cheats = read_cheats(&self.root);
        }
        ui.label(RichText::new(self.t("Widescreen: o jogo desenha a cena 3D mais larga (código de widescreen nas melhorias), sem esticar.")).weak());

        section(ui, self.t("Telas"));
        self.combo(
            ui,
            "Disposição das telas",
            "layout",
            &[
                ("hud", "Tela única: o jogo todo numa tela só (PC, recomendado)"),
                ("overlay", "Tela de cima + de baixo num canto (PC)"),
                ("large_top", "Tela de cima grande + de baixo pequena ao lado"),
                ("stacked", "Uma sobre a outra (como no 3DS)"),
                ("side_by_side", "Lado a lado"),
                ("top_only", "Só a tela de cima"),
                ("bottom_only", "Só a tela de baixo"),
            ],
        );
        if matches!(self.settings.str("layout").as_str(), "overlay" | "large_top" | "hud") {
            let mut size = self.settings.int("small_screen_size").clamp(15, 100) as u32;
            ui.add(egui::Slider::new(&mut size, 15..=100).text(self.t("Tamanho da tela de baixo")).suffix("%"));
            self.settings.set_int("small_screen_size", size as i64);
            self.combo(
                ui,
                "Posição da tela de baixo",
                "small_screen_place",
                &[
                    ("top_left", "Acima à esquerda"),
                    ("top_right", "Acima à direita"),
                    ("middle_right", "No meio à direita"),
                    ("bottom_left", "Abaixo à esquerda"),
                    ("bottom_right", "Abaixo à direita"),
                ],
            );
        }
        // [MIKADO] HUD
        if self.single_screen() && self.addons.0 {
            ui.label(RichText::new(self.t(NO_SINGLE_SCREEN)).color(WARN));
        }
        if self.single_screen() {
            self.check(ui, "Troca sozinha entre o minimapa, a batalha e os menus", "hud_auto");
            let mut panel = self.settings.int("hud_panel_size").clamp(25, 100) as u32;
            ui.add(egui::Slider::new(&mut panel, 25..=100).text(self.t("Tamanho da tela de baixo inteira (batalhas, Burroughs, escolhas)")).suffix("%"));
            self.settings.set_int("hud_panel_size", panel as i64);
        }
        ui.label(RichText::new(self.t("No jogo: F7 ou L3 esconde/mostra a tela de baixo, F9 troca a disposição, F10 troca as telas, F11 tela cheia.")).weak());

        section(ui, self.t("Velocidade"));
        self.combo(ui, "FPS", "fps", &[("30", "30 (como no 3DS)"), ("60", "60"), ("120", "120")]);
        ui.label(RichText::new(self.t("A velocidade do jogo não muda: 60 e 120 desenham 1 ou 3 quadros intermediários entre os do jogo.")).weak());
        ui.horizontal(|ui| {
            self.check(ui, "V-Sync", "vsync").on_hover_text(self.t("Cada imagem aparece uma vez, sincronizada com o monitor, sem cortes (tearing)."));
            if self.settings.bool("vsync") && self.settings.str("fps") == "120" {
                ui.label(RichText::new(self.t("(120 FPS com V-Sync precisa de um monitor de 120 Hz ou mais; senão o jogo mostra 60)")).color(WARN));
            }
        });
        self.check(ui, "Mostrar FPS na barra de título", "show_fps");

        ui.add_space(4.0);
        egui::CollapsingHeader::new(self.t("Opções avançadas")).show(ui, |ui| {
            self.check(ui, "Desenhar o 3D na GPU (necessário para texturas HD, 60/120 FPS)", "hardware_rasterizer");
            self.check(ui, "Usar pacotes de texturas", "texture_packs");
            self.combo(ui, "Apresentação", "renderer", &[("vulkan", "Vulkan"), ("open_gl", "OpenGL")]);
            ui.horizontal(|ui| {
                let busy = self.precompile.is_some() || self.rom.is_none() || !self.exe().is_file();
                if ui.add_enabled(!busy, egui::Button::new(self.t("Pré-compilar shaders"))).clicked() {
                    self.start_precompile(false);
                }
                ui.label(RichText::new(format!("{} {}", self.seed_count(), self.t("variantes conhecidas"))).weak());
            });
            ui.label(RichText::new(self.t("Compila antes as variantes de shader que já apareceram nas suas partidas, para não travar ao vê-las de novo. O JOGAR faz isso sozinho quando há variantes novas.")).weak());
        });
    }

    /// [MIKADO] T122: NVIDIA DLSS: on or off, its mode and model, whether it can run.
    fn dlss_section(&mut self, ui: &mut egui::Ui) {
        self.combo(ui, "Upscaler", "upscaler", &[("off", "Desligado"), ("dlss", "NVIDIA DLSS")]);
        if self.settings.str("upscaler") != "dlss" {
            return;
        }
        self.combo(
            ui,
            "Modo do DLSS",
            "dlss_mode",
            &[
                ("dlaa", "DLAA (100%, só antisserrilhado)"),
                ("quality", "Qualidade (67%)"),
                ("balanced", "Equilibrado (58%)"),
                ("performance", "Desempenho (50%)"),
            ],
        );
        self.combo(ui, "Modelo do DLSS", "dlss_model", &[("4.5", "DLSS 4.5 (preset M, recomendado)"), ("4", "DLSS 4 (preset K, mais leve)")]);
        ui.label(RichText::new(self.t("Só GPUs NVIDIA RTX. Com o DLSS ligado, a resolução interna acima é ignorada: o jogo desenha numa fração da tela (o modo) e o DLSS reconstrói em resolução nativa.")).weak());
        let missing = self.dlss_dlls_missing();
        if !missing.is_empty() {
            ui.label(RichText::new(format!("{}: {}", self.t("Faltam as DLLs do DLSS ao lado do jogo"), missing.join(", "))).color(WARN));
            if ui.button(self.t("Copiar as DLLs do DLSS incluídas")).clicked() {
                self.copy_dlss_dlls();
            }
            return;
        }
        let status = std::fs::read_to_string(self.root.join("cache").join("dlss_status")).unwrap_or_default();
        match status.trim() {
            "ready" => ui.label(RichText::new(self.t("DLSS funcionando nesta GPU")).color(ACCENT)),
            "unsupported" => ui.label(RichText::new(self.t("DLSS não é suportado nesta GPU (o jogo usa a resolução interna)")).color(WARN)),
            _ => ui.label(RichText::new(self.t("O suporte da GPU é verificado ao abrir o jogo")).weak()),
        };
    }

    fn tab_controls(&mut self, ui: &mut egui::Ui) {
        self.python_notice(ui);
        let icons: &[(&str, &'static str)] =
            &[("auto", "Automático (o controle conectado)"), ("xbox", "Xbox"), ("play_station", "PlayStation"), ("console", "Nintendo 3DS (os do jogo)")];
        self.combo(ui, "Ícones dos botões", "button_icons", icons);
        let style = self.settings.str("button_icons");
        let folder = match style.as_str() {
            "xbox" => Some("xbox"),
            "play_station" => Some("playstation"),
            _ => None,
        };
        if folder.is_some_and(|f| !self.icons_installed(f)) {
            ui.colored_label(WARN, self.t("Falta o pacote de ícones: gere-o na aba Mods."));
        }
        ui.horizontal(|ui| {
            match self.controller() {
                Some(name) => ui.label(format!("{}: {name}", self.t("Controle conectado"))),
                None => ui.label(RichText::new(self.t("(nenhum controle detectado)")).weak()),
            };
        });
        ui.label(RichText::new(self.t("O controle segue a posição dos botões do 3DS: o A do 3DS é o botão da direita (B no Xbox, ○ no PlayStation).")).weak());
        ui.label(RichText::new(self.t("Os ícones dos prompts seguem as atribuições do controle abaixo (ex.: X do 3DS no botão de baixo mostra A / ×). Eles são refeitos ao salvar ou jogar.")).weak());
        if self.icon_sources().is_none() {
            ui.colored_label(WARN, self.t("Para os ícones seguirem as atribuições, gere-os uma vez na aba Mods."));
        } else if self.icons_outdated() {
            ui.colored_label(ACCENT, self.t("(os ícones serão atualizados ao salvar ou jogar)"));
        }
        ui.horizontal(|ui| {
            if ui.button(self.t("Restaurar teclado")).clicked() {
                self.settings.table.insert("keys".into(), toml::Value::Table(default_keys()));
            }
            if ui.button(self.t("Restaurar controle")).clicked() {
                self.settings.table.insert("pad".into(), toml::Value::Table(default_pad()));
            }
        });
        match self.capture {
            Some(_) => ui.colored_label(WARN, self.t("Aperte a tecla ou o botão... (Esc cancela)")),
            None => ui.label(RichText::new(self.t("Clique numa atribuição e aperte a tecla ou o botão do controle novo.")).weak()),
        };
        egui::Grid::new("binds").striped(true).num_columns(3).min_col_width(170.0).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.strong(self.t("Botão do 3DS"));
            ui.strong(self.t("Tecla"));
            ui.strong(self.t("Controle"));
            ui.end_row();
            for (i, (key, name, _, pad)) in BUTTONS.iter().enumerate() {
                ui.label(*name);
                let label = if self.capture == Some(Capture::Key(i)) { "...".into() } else { key_label(&self.settings.sub("keys", key)) };
                if ui.add_sized([150.0, 24.0], egui::Button::new(label)).clicked() {
                    self.capture = Some(Capture::Key(i));
                }
                if pad.is_some() {
                    let label = if self.capture == Some(Capture::Pad(i)) { "...".into() } else { pad_label(&self.settings.sub("pad", key)) };
                    if ui.add_sized([190.0, 24.0], egui::Button::new(label)).clicked() {
                        self.capture = Some(Capture::Pad(i));
                    }
                } else {
                    ui.label(RichText::new(self.t(if key.starts_with("circle") { "(analógico esquerdo)" } else { "(analógico direito)" })).weak());
                }
                ui.end_row();
            }
        });
    }

    fn tab_audio(&mut self, ui: &mut egui::Ui) {
        section(ui, self.t("Áudio"));
        let mut volume = (self.settings.float("volume") * 100.0).round() as u32;
        ui.add(egui::Slider::new(&mut volume, 0..=100).text(self.t("Volume")).suffix("%"));
        self.settings.set_float("volume", volume as f64 / 100.0);
        self.check(ui, "Sem som", "mute");
        section(ui, self.t("Idioma do jogo"));
        self.combo(
            ui,
            "Idioma do jogo",
            "language",
            &[
                ("english", "English"),
                ("japanese", "日本語"),
                ("french", "Français"),
                ("german", "Deutsch"),
                ("italian", "Italiano"),
                ("spanish", "Español"),
                ("portuguese", "Português"),
            ],
        );
        ui.label(RichText::new(self.t("Idioma do sistema do 3DS. Shin Megami Tensei IV (EUA) tem só os textos em inglês.")).weak());
        section(ui, self.t("Idioma do launcher"));
        ui.horizontal(|ui| {
            for (lang, name) in [(Lang::Pt, "Português"), (Lang::En, "English"), (Lang::Es, "Español")] {
                ui.radio_value(&mut self.lang, lang, name);
            }
        });
    }

    /// [MIKADO] T150: Python's missing: what's left out, a button to install it and one to look again
    fn python_notice(&mut self, ui: &mut egui::Ui) {
        if self.tools.python.is_some() {
            return;
        }
        ui.label(RichText::new(self.t("Sem Python, o jogo funciona, mas sem os ícones de Xbox/PS e sem o botão Sair do Jogo no menu Burroughs.")).color(WARN));
        ui.horizontal(|ui| {
            if ui.button(self.t("Instalar Python")).clicked() {
                install_python();
            }
            if ui.button(self.t("Verificar de novo")).clicked() {
                self.tools = Tools::find();
            }
        });
        ui.add_space(4.0);
    }

    fn tab_mods(&mut self, ui: &mut egui::Ui) {
        self.python_notice(ui);
        section(ui, self.t("Pacotes de texturas"));
        ui.label(RichText::new(self.t("Cada pasta em mods\\00040000000E5C00\\textures é um pacote (formato Citra / Azahar). Desmarcado, ele vai para a pasta 'disabled'.")).weak());
        ui.horizontal(|ui| {
            if ui.button(self.t("Abrir pasta de mods")).clicked() {
                let dir = self.root.join("mods").join(TITLE_ID);
                let _ = std::fs::create_dir_all(&dir);
                let _ = Command::new("explorer").arg(dir).spawn();
            }
            if ui.add_enabled(self.job.is_none(), egui::Button::new(self.t("Instalar pacote HD..."))).clicked() {
                self.install_hd();
            }
            if ui.button(self.t("Atualizar lista")).clicked() {
                self.scan_packs();
                self.cheats = read_cheats(&self.root);
            }
        });
        if self.packs.is_empty() {
            ui.label(RichText::new(self.t("Nenhum pacote instalado.")).weak());
        }
        let mut toggled = None;
        for (name, on) in &self.packs {
            let mut value = *on;
            if ui.checkbox(&mut value, name).changed() {
                toggled = Some((name.clone(), value));
            }
        }
        if let Some((name, on)) = toggled {
            self.toggle_pack(&name, on);
        }

        section(ui, self.t("Ícones de Xbox / PlayStation"));
        ui.horizontal(|ui| {
            for (style, name) in [("xbox", "Xbox"), ("playstation", "PlayStation")] {
                let ok = self.icons_installed(style);
                ui.label(RichText::new(format!("{name}: {}", self.t(if ok { "instalado" } else { "não instalado" }))).color(if ok { ACCENT } else { WARN }));
            }
            let can = self.job.is_none() && self.rom.is_some();
            if ui.add_enabled(can, egui::Button::new(self.t("Gerar a partir dos .pak..."))).clicked() {
                self.make_icons();
            }
        });
        ui.label(RichText::new(self.t("Escolha Xbox_UI.pak e depois PS4_UI.pak (os pacotes do GameBanana). Precisa do Python.")).weak());

        section(ui, self.t("Melhorias e cheats"));
        ui.label(RichText::new(self.t("Valem na próxima vez que o jogo abrir (o widescreen é ligado pelo formato da tela, em Gráficos). Também no jogo: Esc, Cheats.")).weak());
        let mut changed = None;
        egui::Grid::new("cheats").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (name, on, note) in &self.cheats {
                if name.starts_with("Widescreen") {
                    continue;
                }
                let mut value = *on;
                if ui.checkbox(&mut value, name).changed() {
                    changed = Some((name.clone(), value));
                }
                let short: String = note.chars().take(110).collect();
                ui.label(RichText::new(short).weak());
                ui.end_row();
            }
        });
        if let Some((name, on)) = changed {
            set_cheat(&self.root, &name, on);
            self.cheats = read_cheats(&self.root);
        }
    }
}

/// a titled separator, as Monado's SeparatorText
fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().color(ACCENT));
    ui.separator();
}

/// no console window for helper programs
fn no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
}

fn style(ctx: &egui::Context) {
    // Segoe UI as Monado's launcher, with Segoe UI Symbol for ○ △ □ and arrows
    let mut fonts = egui::FontDefinitions::default();
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
    for (name, file) in [("segoe", "segoeui.ttf"), ("symbol", "seguisym.ttf")].into_iter().rev() {
        if let Ok(bytes) = std::fs::read(windows.join(file)) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            let family = fonts.families.entry(egui::FontFamily::Proportional).or_default();
            if name == "segoe" {
                family.insert(0, name.into());
            } else {
                family.push(name.into());
            }
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        let v = &mut style.visuals;
        v.panel_fill = Color32::from_rgb(18, 20, 26);
        v.window_fill = Color32::from_rgb(18, 20, 26);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(46, 89, 140);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(64, 120, 184);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(80, 140, 210);
        v.selection.bg_fill = Color32::from_rgb(46, 89, 140);
        v.selection.stroke.color = Color32::WHITE;
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(214, 218, 226);
        v.widgets.inactive.fg_stroke.color = Color32::from_rgb(236, 240, 246);
        v.widgets.hovered.fg_stroke.color = Color32::WHITE;
        v.widgets.active.fg_stroke.color = Color32::WHITE;
        // the boxes of checkboxes and radio buttons, dark so their white marks show
        v.widgets.inactive.bg_fill = Color32::from_rgb(44, 50, 62);
        v.widgets.hovered.bg_fill = Color32::from_rgb(64, 120, 184);
        v.widgets.active.bg_fill = Color32::from_rgb(80, 140, 210);
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(110, 130, 160));
        for text in style.text_styles.values_mut() {
            text.size *= 1.12;
        }
    });
}

impl eframe::App for Launcher {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.capture_input(&ctx);
        if let Some(then_play) = self.poll_precompile() {
            if then_play {
                self.play_now();
            }
        }
        if let Some((child, ok, bad)) = self.job.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                let (ok, bad) = (*ok, *bad);
                self.status = self.t(if status.success() { ok } else { bad }).into();
                self.job = None;
                self.scan_packs();
                self.translations = scan_translations(&self.root);
                if std::mem::take(&mut self.play_after_job) {
                    self.play();
                }
            }
        }
        self.poll_install();
        self.poll_update(false);
        if self.precompile.is_some() || self.job.is_some() || self.installing() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let exe_ok = self.exe().is_file();
        let lang = self.lang;
        let t = |pt| lang.t(pt);

        egui::CentralPanel::default().show(root, |ui| {
            // header
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Shin Megami Tensei IV").size(26.0).color(ACCENT));
                    ui.label(RichText::new(t("Recompilação nativa para PC · configurações")).weak());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("ui_lang")
                        .selected_text(match self.lang {
                            Lang::Pt => "Português",
                            Lang::En => "English",
                            Lang::Es => "Español",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.lang, Lang::Pt, "Português");
                            ui.selectable_value(&mut self.lang, Lang::En, "English");
                            ui.selectable_value(&mut self.lang, Lang::Es, "Español");
                        });
                    ui.label(t("Idioma do launcher"));
                });
            });
            // the game (the installer picks it, and shows alone while the game isn't built)
            let setup = !exe_ok || self.installing();
            if !setup && self.tab != Tab::Install { ui.horizontal(|ui| {
                ui.strong(t("Jogo"));
                match &self.rom {
                    Some(rom) => {
                        ui.label(RichText::new(rom.file_name().unwrap_or_default().to_string_lossy()).color(ACCENT));
                        let (update, dlc) = self.addons;
                        let (version, color) = match (update, self.single_screen()) {
                            (true, single) => (t("update v1.2.0"), if single { WARN } else { ACCENT }),
                            (false, true) => ("v1.0.0", ACCENT),
                            (false, false) => (t("sem update ao lado da ROM"), WARN),
                        };
                        ui.label(RichText::new(version).color(color));
                        if dlc {
                            ui.label(RichText::new(t("DLC")).color(ACCENT));
                        }
                    }
                    None => {
                        ui.colored_label(WARN, t("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA)."));
                    }
                }
                if ui.button(t("Escolher ROM...")).clicked() {
                    self.pick_rom(ui.ctx());
                }
            }); }
            ui.add_space(4.0);
            if !setup {
                self.update_card(ui);
            }
            // [MIKADO] T150: until the game is built, the setup in place of the tabs
            if setup {
                ui.separator();
                let bottom = 110.0;
                let to_bottom = self.shot.is_some() && std::env::var_os("SMTIV_SHOT_BOTTOM").is_some();
                egui::ScrollArea::vertical().max_height((ui.available_height() - bottom).max(100.0)).auto_shrink([false, false]).stick_to_bottom(to_bottom).show(ui, |ui| {
                    self.tab_install(ui);
                });
                ui.separator();
                ui.label(RichText::new(t("Não inclui arquivos do jogo: use só a sua própria cópia legal, descriptografada. Não compartilhe o jogo, chaves, saves, código gerado nem assets. Projeto de fãs, sem relação com Atlus, SEGA ou Nintendo.")).weak().size(12.5));
                if !self.status.is_empty() {
                    ui.label(&self.status);
                }
                ui.horizontal(|ui| {
                    if ui.button(t("Sair")).clicked() {
                        self.save_launcher();
                        std::process::exit(0);
                    }
                });
                return;
            }
            // tabs
            ui.horizontal(|ui| {
                for (tab, name) in [
                    (Tab::Graphics, "Gráficos"),
                    (Tab::Controls, "Controles"),
                    (Tab::Audio, "Áudio e idioma"),
                    (Tab::Mods, "Mods"),
                    (Tab::Translations, "Traduções"),
                    (Tab::Install, "Instalação"),
                ] {
                    let selected = self.tab == tab;
                    let text = RichText::new(t(name)).size(17.0);
                    if ui.add(egui::Button::selectable(selected, text).min_size(egui::vec2(132.0, 32.0))).clicked() {
                        self.tab = tab;
                        self.capture = None;
                    }
                }
            });
            ui.separator();
            let bottom = if self.precompile.is_some() { 168.0 } else { 136.0 };
            // --shot with SMTIV_SHOT_BOTTOM: the end of the tab
            let to_bottom = self.shot.is_some() && std::env::var_os("SMTIV_SHOT_BOTTOM").is_some();
            egui::ScrollArea::vertical().max_height((ui.available_height() - bottom).max(100.0)).auto_shrink([false, false]).stick_to_bottom(to_bottom).show(ui, |ui| {
                match self.tab {
                    Tab::Graphics => self.tab_graphics(ui),
                    Tab::Controls => self.tab_controls(ui),
                    Tab::Audio => self.tab_audio(ui),
                    Tab::Mods => self.tab_mods(ui),
                    Tab::Translations => self.tab_translations(ui),
                    Tab::Install => self.tab_install(ui),
                }
            });
            ui.separator();
            ui.label(RichText::new(t("Não inclui arquivos do jogo: use só a sua própria cópia legal, descriptografada. Não compartilhe o jogo, chaves, saves, código gerado nem assets. Projeto de fãs, sem relação com Atlus, SEGA ou Nintendo.")).weak().size(12.5));
            if self.status.is_empty() {
                ui.label(RichText::new(t("Pronto. Saves: save\\   Ajustes: config\\settings.toml")).weak());
            } else {
                ui.label(&self.status);
            }
            if let Some(pc) = &self.precompile {
                let (done, all) = self.progress;
                let then_play = pc.then_play;
                ui.horizontal(|ui| {
                    let label = format!("{} {done} / {all}", t(if then_play { "Preparando shaders antes de jogar" } else { "Pré-compilando shaders" }));
                    let frac = if all > 0 { done as f32 / all as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(frac).text(label).desired_width(ui.available_width() - 120.0));
                    if ui.button(t(if then_play { "Pular" } else { "Parar" })).clicked() {
                        self.stop_precompile();
                    }
                });
            }
            ui.horizontal(|ui| {
                let can_play = exe_ok && self.rom.is_some() && self.precompile.is_none();
                let play = egui::Button::new(RichText::new(t("JOGAR")).size(20.0).strong().color(Color32::WHITE))
                    .fill(Color32::from_rgb(38, 140, 77))
                    .min_size(egui::vec2(200.0, 40.0));
                if ui.add_enabled(can_play, play).clicked() {
                    self.play();
                }
                if ui.button(t("Salvar ajustes")).clicked() {
                    self.status = t(if self.save() { "Ajustes salvos em config\\settings.toml" } else { "Não foi possível salvar config\\settings.toml" }).into();
                    self.refresh_icons();
                }
                if ui.button(t("Valores padrão")).clicked() {
                    let keep = ["keys", "pad", "enhancements", "per_game", "console_id", "nickname", "games"];
                    self.settings.table.retain(|k, _| keep.contains(&&k[..]));
                    self.settings.fill_defaults();
                    self.preset(1);
                    set_widescreen(&self.root, &self.settings);
                    self.cheats = read_cheats(&self.root);
                }
                if ui.button(t("Criar relatório")).on_hover_text(t("Junta num .zip os logs das duas últimas partidas e config\\settings.toml (sem saves nem arquivos do jogo).")).clicked() {
                    self.report();
                }
                if ui.button(t("Sair")).clicked() {
                    self.save_launcher();
                    std::process::exit(0);
                }
            });
        });

        // --shot: a picture of the window after a few frames, then quit
        if let Some((path, _)) = self.shot.clone() {
            self.frames += 1;
            if self.frames == 4 {
                let path = path.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                    save_png(&path, &image);
                    std::process::exit(0);
                })));
            }
            if self.frames > 200 {
                std::process::exit(1);
            }
            ctx.request_repaint();
        }
        let _ = Instant::now();
    }
}

/// a screenshot as a PNG, written by hand (no image crate)
fn save_png(path: &Path, image: &egui::ColorImage) {
    let [w, h] = image.size;
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        for p in &image.pixels[y * w..(y + 1) * w] {
            raw.extend_from_slice(&p.to_array());
        }
    }
    // stored (uncompressed) deflate blocks inside a zlib stream
    let mut z = vec![0x78, 0x01];
    for (i, chunk) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        let n = chunk.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let crc = |data: &[u8]| {
        let mut c = !0u32;
        for &byte in data {
            c ^= byte as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    };
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        png.extend_from_slice(&body);
        png.extend_from_slice(&crc(&body).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    let _ = std::fs::write(path, png);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cheats_turn_on_and_off() {
        let root = std::env::temp_dir().join(format!("mikado-launcher-{}", std::process::id()));
        let path = cheats_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[Macca x2]\n*Doubles Macca.\n00000000 00000002\n\n[Easy Recruit]\n*citra_enabled\n00000001 00000001\n").unwrap();
        let cheats = read_cheats(&root);
        assert_eq!(cheats, vec![("Macca x2".into(), false, "Doubles Macca.".into()), ("Easy Recruit".into(), true, String::new())]);
        set_cheat(&root, "Macca x2", true);
        set_cheat(&root, "Easy Recruit", false);
        let cheats = read_cheats(&root);
        assert!(cheats[0].1 && !cheats[1].1);
        set_cheat(&root, "Macca x2", true);
        assert_eq!(std::fs::read_to_string(&path).unwrap().matches("*citra_enabled").count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn keys_go_by_winit_names() {
        assert_eq!(winit_name(egui::Key::X).as_deref(), Some("KeyX"));
        assert_eq!(winit_name(egui::Key::Num1).as_deref(), Some("Digit1"));
        assert_eq!(winit_name(egui::Key::ArrowUp).as_deref(), Some("ArrowUp"));
        assert_eq!(winit_name(egui::Key::Enter).as_deref(), Some("Enter"));
        assert_eq!(key_label("KeyX"), "X");
    }

    /// a first start: all of the game on one screen, 16:9 with the code that draws it that wide, 30 FPS
    #[test]
    fn a_first_start_has_the_single_screen() {
        let root = std::env::temp_dir().join(format!("mikado-launcher-first-{}", std::process::id()));
        std::fs::create_dir_all(root.join("cheats")).unwrap();
        std::fs::write(root.join("cheats").join(format!("{TITLE_ID}.txt")), "[Widescreen 16:9]\n00000000 1\n\n[Widescreen 21:9]\n00000000 2\n").unwrap();
        let mut settings = Settings::load(&root);
        assert_eq!((settings.str("layout"), settings.str("top_shape"), settings.str("fps")), ("hud".into(), "wide16x9".into(), "30".into()));
        ensure_cheats(&root, &settings);
        let on = |root: &Path| read_cheats(root).iter().map(|c| c.1).collect::<Vec<_>>();
        assert_eq!(on(&root), [true, false]);
        settings.set_str("top_shape", "console");
        ensure_cheats(&root, &settings);
        assert_eq!(on(&root), [true, false], "the player's own file stays as it is");
        set_widescreen(&root, &settings);
        assert_eq!(on(&root), [false, false]);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(CHOICES[FIRST_CHOICE].1, parts(true, false, false, true));
    }

    #[test]
    fn a_first_start_speaks_windows_language() {
        assert!(Lang::of_id(0x0416) == Lang::Pt && Lang::of_id(0x0816) == Lang::Pt);
        assert!(Lang::of_id(0x0C0A) == Lang::Es && Lang::of_id(0x080A) == Lang::Es);
        assert!(Lang::of_id(0x0409) == Lang::En && Lang::of_id(0x0408) == Lang::En);
    }

    #[test]
    fn a_download_is_checked() {
        let file = std::env::temp_dir().join(format!("mikado-launcher-sum-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        assert!(is_the_one(&file, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        assert!(!is_the_one(&file, PACKS[0].1));
        std::fs::remove_file(&file).unwrap();
        assert!(!is_the_one(&file, PACKS[0].1), "a file that isn't there");
    }

    /// a made-up .3ds with nothing but an icon in it: its colours, and where a tile's pixels go
    #[test]
    fn the_icon_comes_from_the_players_copy() {
        let mut rom = vec![0u8; 0x200 * 4 + 0x36C0];
        rom[0x100..0x104].copy_from_slice(b"NCSD");
        rom[0x120] = 1;
        rom[0x300..0x304].copy_from_slice(b"NCCH");
        rom[0x200 + 0x1A0] = 1;
        rom[0x400..0x405].copy_from_slice(b"icon\0");
        rom[0x600..0x604].copy_from_slice(b"SMDH");
        let mut pixel = |i: usize, colour: u16| rom[0x600 + 0x24C0 + i * 2..][..2].copy_from_slice(&colour.to_le_bytes());
        pixel(0, 0xF800);
        pixel(3, 0x07E0);
        pixel(64 * 7 + 4, 0x001F);
        let file = std::env::temp_dir().join(format!("mikado-launcher-icon-{}.3ds", std::process::id()));
        std::fs::write(&file, &rom).unwrap();
        let icon = game_icon(&file).unwrap();
        let at = |x: usize, y: usize| &icon.rgba[(y * 48 + x) * 4..][..4];
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (48, 48, 48 * 48 * 4));
        assert_eq!(at(0, 0), [255, 0, 0, 255]);
        assert_eq!(at(1, 1), [0, 255, 0, 255]);
        assert_eq!(at(8 + 2, 8), [0, 0, 255, 255], "the second row's second tile");
        assert_eq!(at(47, 47), [0, 0, 0, 255]);
        std::fs::remove_file(&file).unwrap();
        assert!(game_icon(&file).is_none());
    }

    #[test]
    fn every_text_has_its_translations() {
        let mut keys: Vec<&str> = TEXT.iter().map(|(k, _, _)| *k).collect();
        keys.sort();
        let len = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), len, "a text is listed twice");
        for text in CREDITS.iter().chain(&[NO_SINGLE_SCREEN, BAD_DOWNLOAD, NO_DOWNLOAD, BY_HAND]).chain(CHOICES.iter().map(|(name, _)| name)) {
            assert!(keys.contains(text), "no translation: {text}");
        }
        for step in [Step::Rust, Step::Gcc, Step::Git, Step::Python, Step::Hd, Step::Game, Step::Dlss, Step::TranslationFiles, Step::TranslateTool, Step::Translation, Step::Packs, Step::Icons, Step::Exit, Step::GetUpdate, Step::PlaceUpdate] {
            assert!(keys.contains(&step.name()), "no translation: {}", step.name());
        }
    }
}
