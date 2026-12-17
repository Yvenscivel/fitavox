//! Translations: English, Portuguese (Brazil) and Spanish.
//!
//! The source texts in the code are in Portuguese; `tr` returns them in the
//! language in use. That language is the one chosen in the settings, or else
//! the system's, or else English.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Pt,
    Es,
}

impl Lang {
    pub fn from_code(code: &str) -> Option<Lang> {
        match code {
            c if c.starts_with("pt") => Some(Lang::Pt),
            c if c.starts_with("es") => Some(Lang::Es),
            c if c.starts_with("en") => Some(Lang::En),
            _ => None,
        }
    }
}

static LANG: OnceLock<Lang> = OnceLock::new();

/// The first of the system's languages that Fitavox speaks; English if none.
pub fn system_lang() -> Lang {
    gtk::glib::language_names()
        .iter()
        .find_map(|name| Lang::from_code(name.as_str()))
        .unwrap_or(Lang::En)
}

/// Picks the language once, at start. `choice` is the setting ("en", "pt",
/// "es"), or `None` to follow the system. Also makes GTK and libadwaita use
/// it for their own texts.
pub fn init(choice: Option<&str>) {
    let lang = choice.and_then(Lang::from_code).unwrap_or_else(system_lang);
    if choice.is_some() {
        let value = match lang {
            Lang::En => "en",
            Lang::Pt => "pt_BR:pt",
            Lang::Es => "es",
        };
        // Safe: called at the very start of main, before any thread exists.
        unsafe { std::env::set_var("LANGUAGE", value) };
    }
    let _ = LANG.set(lang);
}

pub fn lang() -> Lang {
    *LANG.get().unwrap_or(&Lang::En)
}

/// The text in the language in use.
pub fn tr(pt: &'static str) -> &'static str {
    let lang = lang();
    if lang == Lang::Pt {
        return pt;
    }
    match TABLE.iter().find(|(key, _, _)| *key == pt) {
        Some((_, en, es)) => {
            if lang == Lang::Es {
                es
            } else {
                en
            }
        }
        None => pt,
    }
}

/// (Portuguese, English, Spanish)
const TABLE: &[(&str, &str, &str)] = &[
    // area selector
    ("Escolher área", "Choose area", "Elegir área"),
    (
        "Arraste para escolher a área  ·  Enter grava  ·  Esc cancela",
        "Drag to choose the area  ·  Enter records  ·  Esc cancels",
        "Arrastra para elegir el área  ·  Enter graba  ·  Esc cancela",
    ),
    ("Cancelar", "Cancel", "Cancelar"),
    ("Tela inteira", "Full screen", "Pantalla completa"),
    ("Gravar esta área", "Record this area", "Grabar esta área"),
    // floating control
    ("Fitavox — gravando", "Fitavox — recording", "Fitavox — grabando"),
    ("Pausar", "Pause", "Pausar"),
    ("Parar e salvar", "Stop and save", "Detener y guardar"),
    ("Esconder", "Hide", "Ocultar"),
    ("Continuar", "Resume", "Continuar"),
    // settings
    ("Ajustes", "Settings", "Ajustes"),
    ("Gravação", "Recording", "Grabación"),
    ("Vídeo", "Video", "Vídeo"),
    ("Formato do vídeo", "Video format", "Formato de vídeo"),
    ("Qualidade da imagem", "Picture quality", "Calidad de imagen"),
    (
        "Telas menores que a opção ficam no tamanho original",
        "Screens smaller than the option keep their own size",
        "Las pantallas más pequeñas que la opción mantienen su tamaño",
    ),
    ("Quadros por segundo", "Frames per second", "Fotogramas por segundo"),
    (
        "Perguntar qual tela gravar toda vez",
        "Ask which screen to record every time",
        "Preguntar qué pantalla grabar cada vez",
    ),
    (
        "Desligado, repete a última tela escolhida",
        "When off, the last chosen screen is used again",
        "Desactivado, repite la última pantalla elegida",
    ),
    (
        "Esconder esta janela ao gravar a tela inteira",
        "Hide this window when recording the full screen",
        "Ocultar esta ventana al grabar la pantalla completa",
    ),
    (
        "Desligue se ela fica num segundo monitor; em Área e Janela ela sempre fica aberta",
        "Turn off if it sits on a second monitor; in Area and Window it always stays open",
        "Desactívalo si está en un segundo monitor; en Área y Ventana siempre queda abierta",
    ),
    ("Só áudio", "Audio only", "Solo audio"),
    (
        "Formato usado no modo Só áudio",
        "Format used in Audio only mode",
        "Formato usado en el modo Solo audio",
    ),
    ("Formato do áudio", "Audio format", "Formato de audio"),
    ("WAV (sem compressão)", "WAV (uncompressed)", "WAV (sin compresión)"),
    ("Geral", "General", "General"),
    ("Contagem antes de gravar", "Countdown before recording", "Cuenta atrás antes de grabar"),
    ("Sem contagem", "No countdown", "Sin cuenta atrás"),
    ("3 segundos", "3 seconds", "3 segundos"),
    ("5 segundos", "5 seconds", "5 segundos"),
    ("10 segundos", "10 seconds", "10 segundos"),
    ("Pasta das gravações", "Recordings folder", "Carpeta de grabaciones"),
    ("Escolher pasta", "Choose folder", "Elegir carpeta"),
    ("Idioma", "Language", "Idioma"),
    ("Idioma do sistema", "System language", "Idioma del sistema"),
    (
        "Reinicie o Fitavox para trocar o idioma",
        "Restart Fitavox to change the language",
        "Reinicia Fitavox para cambiar el idioma",
    ),
    ("Reiniciar", "Restart", "Reiniciar"),
    ("Atalhos do teclado", "Keyboard shortcuts", "Atajos de teclado"),
    (
        "Funcionam em qualquer lugar do GNOME, mesmo com a janela escondida",
        "They work anywhere in GNOME, even with the window hidden",
        "Funcionan en cualquier parte de GNOME, incluso con la ventana oculta",
    ),
    (
        "Abrir, ou parar e salvar a gravação",
        "Open, or stop and save the recording",
        "Abrir, o detener y guardar la grabación",
    ),
    (
        "Mostrar ou esconder o controle flutuante",
        "Show or hide the floating control",
        "Mostrar u ocultar el control flotante",
    ),
    ("Pausar ou continuar", "Pause or resume", "Pausar o continuar"),
    // main window
    ("Área da tela", "Screen area", "Área de la pantalla"),
    ("Uma janela", "A window", "Una ventana"),
    ("Abrir pasta das gravações", "Open recordings folder", "Abrir carpeta de grabaciones"),
    ("Sobre o Fitavox", "About Fitavox", "Acerca de Fitavox"),
    ("Menu", "Menu", "Menú"),
    ("PRONTO", "READY", "LISTO"),
    ("Começar a gravar", "Start recording", "Empezar a grabar"),
    ("TELA", "SCREEN", "PANTALLA"),
    ("ÁREA", "AREA", "ÁREA"),
    ("JANELA", "WINDOW", "VENTANA"),
    ("SÓ ÁUDIO", "AUDIO ONLY", "SOLO AUDIO"),
    ("SOM DO PC", "PC SOUND", "SONIDO DEL PC"),
    ("MICROFONE", "MICROPHONE", "MICRÓFONO"),
    ("AJUSTES", "SETTINGS", "AJUSTES"),
    ("MODO", "MODE", "MODO"),
    ("ENTRADAS", "INPUTS", "ENTRADAS"),
    ("VÍDEO", "VIDEO", "VÍDEO"),
    ("ÁUDIO", "AUDIO", "AUDIO"),
    ("GRAVAÇÕES", "RECORDINGS", "GRABACIONES"),
    ("Abrir pasta", "Open folder", "Abrir carpeta"),
    ("Atualizar", "Refresh", "Actualizar"),
    ("APERTE REC PARA COMEÇAR", "PRESS REC TO START", "PULSA REC PARA EMPEZAR"),
    ("NENHUM VÍDEO AINDA", "NO VIDEOS YET", "AÚN NO HAY VÍDEOS"),
    ("NENHUM ÁUDIO AINDA", "NO AUDIO YET", "AÚN NO HAY AUDIOS"),
    ("Sem vídeo, sem cursor", "No video, no cursor", "Sin vídeo, sin cursor"),
    ("Mostrar o cursor no vídeo", "Show the cursor in the video", "Mostrar el cursor en el vídeo"),
    (
        "O cursor só pode ser trocado antes de começar a gravar",
        "The cursor can only be changed before recording starts",
        "El cursor solo se puede cambiar antes de empezar a grabar",
    ),
    ("SEM SOM", "NO SOUND", "SIN SONIDO"),
    ("CONTAGEM", "COUNTDOWN", "CUENTA ATRÁS"),
    ("LIGUE O SOM DO PC OU O MIC", "TURN ON PC SOUND OR MIC", "ACTIVA EL SONIDO DEL PC O EL MIC"),
    ("PREPARANDO", "PREPARING", "PREPARANDO"),
    ("PARAR", "STOP", "PARAR"),
    ("GRAVANDO", "RECORDING", "GRABANDO"),
    ("SALVANDO", "SAVING", "GUARDANDO"),
    ("PAUSA", "PAUSED", "PAUSA"),
    (
        "Ligue o som do PC ou o microfone para gravar só áudio",
        "Turn on PC sound or the microphone to record audio only",
        "Activa el sonido del PC o el micrófono para grabar solo audio",
    ),
    (
        "PREPARANDO A GRAVAÇÃO DE ÁUDIO",
        "PREPARING THE AUDIO RECORDING",
        "PREPARANDO LA GRABACIÓN DE AUDIO",
    ),
    (
        "DEIXE ESTA JANELA FORA DA ÁREA",
        "KEEP THIS WINDOW OUTSIDE THE AREA",
        "DEJA ESTA VENTANA FUERA DEL ÁREA",
    ),
    (
        "SÓ A JANELA ESCOLHIDA ENTRA NO VÍDEO",
        "ONLY THE CHOSEN WINDOW GOES INTO THE VIDEO",
        "SOLO LA VENTANA ELEGIDA ENTRA EN EL VÍDEO",
    ),
    (
        "A JANELA SOME QUANDO A GRAVAÇÃO COMEÇAR",
        "THIS WINDOW HIDES WHEN RECORDING STARTS",
        "ESTA VENTANA SE OCULTA AL EMPEZAR A GRABAR",
    ),
    (
        "ESTA JANELA VAI APARECER NO VÍDEO",
        "THIS WINDOW WILL SHOW IN THE VIDEO",
        "ESTA VENTANA APARECERÁ EN EL VÍDEO",
    ),
    ("Gravação salva", "Recording saved", "Grabación guardada"),
    ("Abrir", "Open", "Abrir"),
    ("A gravação falhou", "The recording failed", "La grabación falló"),
    ("Reproduzir", "Play", "Reproducir"),
    ("Mostrar na pasta", "Show in folder", "Mostrar en la carpeta"),
    ("Renomear", "Rename", "Renombrar"),
    ("Mover para a lixeira", "Move to trash", "Mover a la papelera"),
    ("Não foi possível abrir", "Could not open", "No se pudo abrir"),
    ("Renomear gravação", "Rename recording", "Renombrar grabación"),
    ("Nome inválido", "Invalid name", "Nombre no válido"),
    (
        "Já existe uma gravação com esse nome",
        "A recording with this name already exists",
        "Ya existe una grabación con ese nombre",
    ),
    ("Não foi possível renomear", "Could not rename", "No se pudo renombrar"),
    ("Movido para a lixeira", "Moved to trash", "Movido a la papelera"),
    ("Não foi possível apagar", "Could not delete", "No se pudo borrar"),
    (
        "Grave a tela, uma área, uma janela ou só o áudio do seu computador.",
        "Record the screen, an area, a window or just the audio of your computer.",
        "Graba la pantalla, un área, una ventana o solo el audio de tu ordenador.",
    ),
    // errors shown to the person
    (
        "Nada para gravar: ligue o som do computador ou o microfone.",
        "Nothing to record: turn on the computer sound or the microphone.",
        "Nada que grabar: activa el sonido del ordenador o el micrófono.",
    ),
    (
        "Não foi possível criar a pasta de destino",
        "Could not create the destination folder",
        "No se pudo crear la carpeta de destino",
    ),
    ("Não foi possível iniciar a gravação", "Could not start the recording", "No se pudo iniciar la grabación"),
    ("Plugin do GStreamer ausente", "Missing GStreamer plugin", "Falta el plugin de GStreamer"),
    (
        "O portal de captura de tela não respondeu",
        "The screen capture portal did not respond",
        "El portal de captura de pantalla no respondió",
    ),
    ("GNOME recusou a captura de tela", "GNOME refused the screen capture", "GNOME rechazó la captura de pantalla"),
    ("Nenhuma tela foi escolhida", "No screen was chosen", "No se eligió ninguna pantalla"),
];

#[cfg(test)]
mod tests {
    use super::TABLE;

    #[test]
    fn keys_are_unique() {
        for (i, (key, _, _)) in TABLE.iter().enumerate() {
            assert!(
                !TABLE[i + 1..].iter().any(|(k, _, _)| k == key),
                "duplicated key: {key}"
            );
        }
    }
}
