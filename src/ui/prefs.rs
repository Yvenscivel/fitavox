//! Settings dialog.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::gio;

use crate::config::{AudioFormat, Quality, Settings, VideoFormat};

const DELAYS: [u32; 4] = [0, 3, 5, 10];
const RATES: [u32; 2] = [30, 60];

pub fn show(
    parent: &impl IsA<gtk::Widget>,
    settings: Rc<RefCell<Settings>>,
    on_change: Rc<dyn Fn()>,
) {
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title("Ajustes");
    dialog.set_search_enabled(false);

    let page = adw::PreferencesPage::new();
    page.set_title("Gravação");
    page.set_icon_name(Some("media-record-symbolic"));

    // --- video
    let video = adw::PreferencesGroup::new();
    video.set_title("Vídeo");

    let st = settings.borrow().clone();

    let vformat = combo(
        "Formato do vídeo",
        &VideoFormat::ALL.map(|f| f.label()),
        VideoFormat::ALL.iter().position(|f| *f == st.video_format).unwrap_or(0),
    );
    hook(&vformat, &settings, &on_change, |s, i| s.video_format = VideoFormat::ALL[i]);

    let quality = combo(
        "Qualidade da imagem",
        &Quality::ALL.map(|q| q.label()),
        Quality::ALL.iter().position(|q| *q == st.quality).unwrap_or(0),
    );
    quality.set_subtitle("Telas menores que a opção ficam no tamanho original");
    hook(&quality, &settings, &on_change, |s, i| s.quality = Quality::ALL[i]);

    let fps = combo(
        "Quadros por segundo",
        &["30 fps", "60 fps"],
        RATES.iter().position(|r| *r == st.framerate).unwrap_or(0),
    );
    hook(&fps, &settings, &on_change, |s, i| s.framerate = RATES[i]);

    let ask = adw::SwitchRow::builder()
        .title("Perguntar qual tela gravar toda vez")
        .subtitle("Desligado, repete a última tela escolhida")
        .active(st.ask_screen_every_time)
        .build();
    {
        let settings = settings.clone();
        let on_change = on_change.clone();
        ask.connect_active_notify(move |row| {
            let mut s = settings.borrow_mut();
            s.ask_screen_every_time = row.is_active();
            if row.is_active() {
                s.restore_token = None;
            }
            drop(s);
            on_change();
        });
    }
    let hide = adw::SwitchRow::builder()
        .title("Esconder esta janela ao gravar a tela inteira")
        .subtitle("Desligue se ela fica num segundo monitor; em Área e Janela ela sempre fica aberta")
        .active(st.hide_window_on_screen)
        .build();
    {
        let settings = settings.clone();
        let on_change = on_change.clone();
        hide.connect_active_notify(move |row| {
            settings.borrow_mut().hide_window_on_screen = row.is_active();
            on_change();
        });
    }
    video.add(&vformat);
    video.add(&quality);
    video.add(&fps);
    video.add(&ask);
    video.add(&hide);

    // --- audio
    let audio = adw::PreferencesGroup::new();
    audio.set_title("Só áudio");
    audio.set_description(Some("Formato usado quando o modo \"Só áudio\" está escolhido"));
    let aformat = combo(
        "Formato do áudio",
        &AudioFormat::ALL.map(|f| f.label()),
        AudioFormat::ALL.iter().position(|f| *f == st.audio_format).unwrap_or(0),
    );
    hook(&aformat, &settings, &on_change, |s, i| s.audio_format = AudioFormat::ALL[i]);
    audio.add(&aformat);

    // --- general
    let general = adw::PreferencesGroup::new();
    general.set_title("Geral");
    let delay = combo(
        "Contagem antes de gravar",
        &["Sem contagem", "3 segundos", "5 segundos", "10 segundos"],
        DELAYS.iter().position(|d| *d == st.delay_seconds).unwrap_or(1),
    );
    hook(&delay, &settings, &on_change, |s, i| s.delay_seconds = DELAYS[i]);

    let folder_row = adw::ActionRow::builder()
        .title("Pasta das gravações")
        .subtitle(st.folder().display().to_string())
        .build();
    let pick = gtk::Button::from_icon_name("folder-open-symbolic");
    pick.set_valign(gtk::Align::Center);
    pick.add_css_class("flat");
    pick.set_tooltip_text(Some("Escolher pasta"));
    folder_row.add_suffix(&pick);
    folder_row.set_activatable_widget(Some(&pick));
    {
        let settings = settings.clone();
        let on_change = on_change.clone();
        let folder_row = folder_row.clone();
        let dialog = dialog.clone();
        pick.connect_clicked(move |_| {
            let chooser = gtk::FileDialog::builder()
                .title("Pasta das gravações")
                .modal(true)
                .initial_folder(&gio::File::for_path(settings.borrow().folder()))
                .build();
            let root = dialog.root().and_downcast::<gtk::Window>();
            let settings = settings.clone();
            let on_change = on_change.clone();
            let folder_row = folder_row.clone();
            chooser.select_folder(root.as_ref(), None::<&gio::Cancellable>, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    folder_row.set_subtitle(&path.display().to_string());
                    settings.borrow_mut().folder = Some(path);
                    on_change();
                }
            });
        });
    }
    general.add(&delay);
    general.add(&folder_row);

    // --- shortcuts (informative)
    let keys = adw::PreferencesGroup::new();
    keys.set_title("Atalhos do teclado");
    keys.set_description(Some("Funcionam em qualquer lugar do GNOME, mesmo com a janela escondida"));
    for (combo_text, what) in [
        ("Ctrl + Shift + Alt + R", "Abrir, ou parar e salvar a gravação"),
        ("Ctrl + Shift + Alt + T", "Mostrar ou esconder o controle flutuante"),
        ("Ctrl + Shift + Alt + P", "Pausar ou continuar"),
    ] {
        let row = adw::ActionRow::builder().title(what).build();
        let label = gtk::Label::new(Some(combo_text));
        label.add_css_class("chip");
        label.set_valign(gtk::Align::Center);
        row.add_suffix(&label);
        keys.add(&row);
    }

    page.add(&video);
    page.add(&audio);
    page.add(&general);
    page.add(&keys);
    dialog.add(&page);
    dialog.present(Some(parent));
}

fn combo(title: &str, items: &[&str], selected: usize) -> adw::ComboRow {
    let model = gtk::StringList::new(items);
    let row = adw::ComboRow::builder().title(title).model(&model).build();
    row.set_selected(selected as u32);
    row
}

fn hook(
    row: &adw::ComboRow,
    settings: &Rc<RefCell<Settings>>,
    on_change: &Rc<dyn Fn()>,
    apply: impl Fn(&mut Settings, usize) + 'static,
) {
    let settings = settings.clone();
    let on_change = on_change.clone();
    row.connect_selected_notify(move |row| {
        let i = row.selected();
        if i == gtk::INVALID_LIST_POSITION {
            return;
        }
        apply(&mut settings.borrow_mut(), i as usize);
        on_change();
    });
}
