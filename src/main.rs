mod geometry;
mod models;
mod platform;
mod speech;
mod ui;

use models::{Language, languages};
use platform::Insert;
use rune::{App, AppHandle, AppSpec, Key, Tx, WindowOptions};
use serde::{Deserialize, Serialize};
use speech::Update;
use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    sync::{OnceLock, mpsc},
    thread,
};

static APP: OnceLock<AppHandle<State>> = OnceLock::new();
const PREFS: (f32, f32) = (432., 522.);
const LIVE: (f32, f32) = (548., geometry::MIN_HEIGHT);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
impl Theme {
    fn scheme(self) -> rune::ColorScheme {
        match self {
            Self::System => rune::ColorScheme::System,
            Self::Light => rune::ColorScheme::Light,
            Self::Dark => rune::ColorScheme::Dark,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
struct Config {
    theme: Theme,
    lang: String,
    mic: String,
    key: platform::Shortcut,
    position: usize,
    anchor: Option<geometry::Anchor>,
    custom_key: bool,
    auto_insert: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            lang: "ru".into(),
            mic: String::new(),
            key: Default::default(),
            position: 4,
            anchor: None,
            custom_key: false,
            auto_insert: true,
        }
    }
}
fn config_path() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/Application Support/Molvi/preferences.json"))
}
fn config_writer() -> mpsc::Sender<Config> {
    let (tx, rx) = mpsc::channel::<Config>();
    thread::spawn(move || {
        for cfg in rx {
            let save = || -> anyhow::Result<()> {
                let path = config_path().ok_or_else(|| anyhow::anyhow!("Нет домашней папки"))?;
                fs::create_dir_all(path.parent().unwrap())?;
                let temp = path.with_extension("tmp");
                fs::write(&temp, serde_json::to_vec_pretty(&cfg)?)?;
                fs::rename(temp, path)?;
                Ok(())
            };
            if save().is_err() {
                post(|s, _| s.note = "Не удалось сохранить настройки".into());
            }
        }
    });
    tx
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Hidden,
    Choices,
    Settings,
    Languages,
    Microphones,
    Keys,
    Delete(&'static str),
    Live,
    Result,
    Permission,
}
impl Page {
    fn preferences(self) -> bool {
        matches!(
            self,
            Self::Settings
                | Self::Choices
                | Self::Keys
                | Self::Languages
                | Self::Microphones
                | Self::Delete(_)
        )
    }
    fn size(self) -> (f32, f32) {
        match self {
            Self::Live | Self::Result => LIVE,
            Self::Permission => (450., 198.),
            Self::Languages => (PREFS.0, 580.),
            Self::Delete(_) => (PREFS.0, 262.),
            _ => PREFS,
        }
    }
}
struct State {
    page: Page,
    query: rune::TextEdit,
    package_error: Option<String>,
    removing: bool,
    confirm_delete: bool,
    copy_after: Option<std::time::Instant>,
    menu_anchor: Option<[f32; 4]>,
    return_note: Option<String>,
    insertion: Insert,
    config: Config,
    write: Option<mpsc::Sender<Config>>,
    os: String,
    packs: HashSet<String>,
    busy: Option<(&'static str, u8)>,
    devices: Vec<String>,
    note: String,
    autostart: bool,
    trusted: bool,
    shortcut: bool,
    work: [f32; 4],
    placed: bool,
    gesture: Option<geometry::Gesture>,
    text_height: f32,
    capturing: bool,
    pending: Option<platform::Shortcut>,
    stop: Option<mpsc::Sender<bool>>,
    finishing: bool,
    cancel: bool,
    ready: bool,
    detected: String,
    committed: String,
    partial: String,
    levels: [f32; 15],
}
fn code(s: &str) -> &str {
    s.split(['-', '_']).next().unwrap_or(s)
}
fn language(id: &str) -> Option<&'static Language> {
    languages().iter().find(|l| l.code == id)
}
fn installed() -> HashSet<String> {
    languages()
        .iter()
        .filter(|l| models::installed(&l.pack))
        .map(|l| l.pack.clone())
        .collect()
}
impl State {
    fn new() -> Self {
        let prefs = config_path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|v| serde_json::from_slice::<Config>(&v).ok());
        let packs = installed();
        let page = if packs.is_empty() {
            Page::Languages
        } else if prefs.is_some() {
            Page::Hidden
        } else {
            Page::Settings
        };
        let mut config = prefs.unwrap_or_default();
        config.position = config.position.min(5);
        let os = platform::system_language();
        // У старого режима больше нет строки в настройках. Сохраняем ранее
        // разрешённый им язык как обычный явный выбор, если модель доступна.
        if config.lang == "system" {
            config.lang = languages()
                .iter()
                .find(|l| code(&l.code) == os && packs.contains(&l.pack))
                .map_or_else(|| "auto".into(), |l| l.code.clone());
        }
        Self {
            page,
            query: Default::default(),
            package_error: None,
            removing: false,
            confirm_delete: false,
            copy_after: None,
            os,
            menu_anchor: None,
            return_note: None,
            insertion: Insert::Done,
            config,
            packs,
            write: None,
            busy: None,
            devices: vec![],
            note: String::new(),
            autostart: false,
            trusted: false,
            shortcut: true,
            work: [0., 0., 1440., 900.],
            placed: false,
            gesture: None,
            text_height: geometry::MIN_HEIGHT,
            capturing: false,
            pending: None,
            stop: None,
            finishing: false,
            cancel: false,
            ready: false,
            detected: String::new(),
            committed: String::new(),
            partial: String::new(),
            levels: [0.; 15],
        }
    }
    fn selected(&self) -> &str {
        &self.config.lang
    }
    fn access_needed(&self) -> bool {
        !self.trusted && (self.config.auto_insert || self.config.key.is_modifier())
    }
    fn idle_settings(&self) -> bool {
        matches!(
            self.page,
            Page::Settings | Page::Microphones | Page::Choices | Page::Keys
        )
    }
    fn installed_languages(&self) -> impl Iterator<Item = &'static Language> + '_ {
        languages().iter().filter(|l| self.packs.contains(&l.pack))
    }
    fn available(&self, id: &str) -> bool {
        if id == "auto" {
            !self.packs.is_empty()
        } else {
            language(id).is_some_and(|l| self.packs.contains(&l.pack))
        }
    }
    fn save(&self) {
        if let Some(w) = &self.write {
            let _ = w.send(self.config.clone());
        }
    }
    fn start_capture(&mut self, tx: &mut Tx) {
        self.go(Page::Keys, tx);
        self.pending = None;
        self.capturing = true;
        if self.write.is_some() {
            platform::capture();
        }
    }
    fn apply_key(&mut self, tx: &mut Tx) {
        let Some(k) = self.pending.clone() else {
            return;
        };
        if k.is_modifier() && !platform::trusted() {
            platform::request_access();
            self.note = "После разрешения нажмите «Сохранить» ещё раз".into();
            return;
        }
        if !platform::set_hotkey(&k) {
            self.note = "Клавиша занята или недоступна. Попробуйте другую".into();
            return;
        }
        self.config.key = k;
        self.config.custom_key = true;
        self.shortcut = true;
        self.save();
        self.go(Page::Settings, tx);
    }
    fn language_name(&self) -> &str {
        match self.config.lang.as_str() {
            "auto" => "Автоматически",
            id => language(id).map_or(id, |l| l.name.as_str()),
        }
    }
    fn refresh_access(&mut self, trusted: bool, bind: impl FnOnce(&platform::Shortcut) -> bool) {
        self.trusted = trusted;
        // После обновления локального приложения macOS может запросить доступ
        // заново. Вернуть сохранённую Fn, не заставляя выбирать её второй раз.
        if self.config.key.is_modifier() {
            if !trusted {
                self.shortcut = false;
            } else if !self.shortcut {
                self.shortcut = bind(&self.config.key);
            }
        }
    }
    fn sync_menu(&self) {
        if self.write.is_none() {
            return;
        }
        let live = self.page == Page::Live;
        platform::menu(serde_json::json!({
            "key": if self.shortcut { self.config.key.label() } else { String::new() },
            "live": live,
            "finishing": live && self.finishing,
            "prefs": self.page.preferences(),
            "result": self.has_result(),
            "watch": self.page.preferences() || self.page==Page::Result
                || (self.config.key.is_modifier() && !self.trusted),
            "trusted": self.trusted
        }));
    }
    fn has_result(&self) -> bool {
        self.return_note.is_some() || (self.page == Page::Result && !self.committed.is_empty())
    }
    fn go(&mut self, page: Page, tx: &mut Tx) {
        let old = self.page;
        if old == Page::Keys && page != Page::Keys {
            if self.capturing && self.write.is_some() {
                platform::cancel_capture();
            }
            self.capturing = false;
            self.pending = None;
        }
        if old == Page::Result && page.preferences() && !self.committed.is_empty() {
            self.return_note = Some(std::mem::take(&mut self.note));
        }
        if page.preferences() && !old.preferences() {
            self.menu_anchor = self.write.as_ref().and_then(|_| platform::menu_anchor());
        } else if !page.preferences() {
            self.menu_anchor = None;
        }
        if old == Page::Languages && page != Page::Languages && self.write.is_some() {
            platform::search_focus(false);
        }
        if page != Page::Languages && !matches!(page, Page::Delete(_)) {
            self.query = Default::default();
        }
        self.confirm_delete = false;
        if page == Page::Languages {
            tx.focus("search", tx.by_keys());
        }
        if page == Page::Live {
            self.text_height = geometry::MIN_HEIGHT;
        }
        self.note.clear();
        if page == Page::Languages
            && let Some(err) = self.package_error.take()
        {
            self.note = err;
        }
        self.page = page;
        if page == Page::Settings && self.write.is_some() {
            self.refresh_access(platform::trusted(), platform::set_hotkey);
            self.autostart = platform::autostart();
        }
        if page == Page::Result {
            // Двойной клик «Завершить» не должен заодно менять буфер обмена.
            self.copy_after = (old == Page::Live)
                .then(|| std::time::Instant::now() + std::time::Duration::from_millis(450));
            self.note = self
                .return_note
                .take()
                .unwrap_or_else(|| self.insertion.message().into());
        }
        if page != Page::Hidden {
            self.reposition(tx);
        }
        if self.write.is_some()
            && let Some(app) = APP.get()
        {
            if page == Page::Hidden {
                app.hide();
            } else if old == Page::Hidden {
                app.show();
            }
        }
        self.sync_menu();
        if self.write.is_some() && page == Page::Languages {
            platform::search_focus(true);
        }
    }
    fn close(&mut self, tx: &mut Tx) {
        if self.page == Page::Live {
            self.finish(false);
            return;
        }
        if self.return_note.is_some() {
            self.go(Page::Result, tx);
            return;
        }
        if self.has_result() {
            self.confirm_delete = !self.confirm_delete;
            tx.focus(
                if self.confirm_delete { "keep" } else { "copy" },
                tx.by_keys(),
            );
            return;
        }
        self.dismiss(tx);
    }
    fn dismiss(&mut self, tx: &mut Tx) {
        self.committed.clear();
        self.partial.clear();
        self.go(Page::Hidden, tx);
    }
    fn status_click(&mut self, tx: &mut Tx) {
        match self.page {
            Page::Live => self.finish(true),
            Page::Result if self.has_result() => {
                self.confirm_delete = false;
                if self.write.is_some()
                    && let Some(app) = APP.get()
                {
                    app.show();
                }
            }
            Page::Permission => self.close(tx),
            _ => self.toggle_settings(tx),
        }
    }
    fn toggle_settings(&mut self, tx: &mut Tx) {
        if self.page.preferences() {
            self.close(tx)
        } else if self.page != Page::Live {
            self.go(Page::Settings, tx)
        }
    }
    fn back(&mut self, tx: &mut Tx) {
        match self.page {
            Page::Delete(_) => self.go(Page::Languages, tx),
            Page::Languages | Page::Choices | Page::Microphones | Page::Keys => {
                self.go(Page::Settings, tx)
            }
            _ => self.close(tx),
        }
    }
    fn choose(&mut self, lang: &str, tx: &mut Tx) {
        if !self.available(lang) || self.removing {
            return;
        }
        self.config.lang = lang.into();
        if self.write.is_some() {
            speech::prepare(self.selected());
        }
        self.save();
        if matches!(self.page, Page::Languages | Page::Choices) {
            self.go(Page::Settings, tx)
        } else {
            self.sync_menu()
        }
    }
    fn package(&mut self, l: &'static Language, remove: bool) {
        if self.busy.is_some() || self.page == Page::Live {
            return;
        }
        self.removing = remove;
        let first = self.packs.is_empty();
        self.busy = Some((&l.pack, 0));
        self.sync_menu();
        self.note.clear();
        thread::spawn(move || {
            let res = if remove {
                models::remove(&l.pack)
            } else {
                models::install(&l.pack, |n| post(move |s, _| s.busy = Some((&l.pack, n))))
            };
            let packs = installed();
            post(move |s, tx| {
                s.busy = None;
                s.removing = false;
                s.packs = packs;
                s.sync_menu();
                if let Err(err) = res {
                    if s.page.preferences() {
                        s.note = format!("{err}");
                    } else {
                        s.package_error = Some(err.to_string());
                    }
                    return;
                }
                if remove {
                    if !s.available(s.selected()) {
                        s.config.lang = languages()
                            .iter()
                            .find(|v| s.available(&v.code))
                            .map_or_else(|| "ru".into(), |v| v.code.clone());
                    }
                    if matches!(s.page, Page::Delete(_)) {
                        s.go(Page::Languages, tx);
                    }
                } else if first {
                    s.config.lang = l.code.clone();
                    if s.page == Page::Languages {
                        s.go(Page::Settings, tx);
                    }
                }
                if s.page == Page::Choices {
                    s.reposition(tx);
                }
                if first || remove {
                    speech::prepare(s.selected());
                    s.save();
                }
                s.sync_menu();
            });
        });
    }
    fn toggle(&mut self, tx: &mut Tx) {
        if self.capturing {
            return;
        }
        if self.page == Page::Live {
            self.finish(true);
            return;
        }
        if self.has_result() {
            if self.page != Page::Result {
                self.go(Page::Result, tx);
            } else {
                self.confirm_delete = false;
                self.note = "Сначала скопируйте или удалите этот текст.".into();
            }
            return;
        }
        if self.removing {
            self.go(Page::Languages, tx);
            return;
        }
        if !self.available(self.selected()) {
            self.go(Page::Languages, tx);
            self.note = "Сначала скачайте или выберите язык".into();
            return;
        }
        match platform::mic_permission() {
            0 => {
                self.go(Page::Permission, tx);
                platform::request_mic();
                return;
            }
            1 => {
                self.go(Page::Permission, tx);
                return;
            }
            _ => {}
        }
        // Микрофон стартует сразу после разрешения, а не после запросов AX и
        // создания окна. Ответы попадут в Rune уже по окончании этого обработчика.
        let (sender, receiver) = mpsc::channel();
        self.stop = Some(sender);
        let (lang, mic) = (self.selected().to_owned(), self.config.mic.clone());
        thread::spawn(move || {
            let result = speech::run(&lang, &mic, receiver, |update| {
                post(move |s, _| s.progress(update))
            });
            post(move |s, tx| s.complete(result, tx));
        });
        if self.page.preferences() {
            platform::search_focus(false);
        }
        self.refresh_access(platform::trusted(), platform::set_hotkey);
        self.insertion = if self.config.auto_insert {
            platform::target()
        } else {
            Insert::Manual
        };
        self.committed.clear();
        self.partial.clear();
        self.detected.clear();
        self.levels = [0.; 15];
        self.ready = false;
        self.finishing = false;
        self.cancel = false;
        self.go(Page::Live, tx);
    }
    fn progress(&mut self, event: Update) {
        match event {
            Update::Text(a, b) => {
                self.committed = a;
                self.partial = b;
            }
            Update::Ready => self.ready = true,
            Update::Level(v) => {
                self.levels.rotate_left(1);
                self.levels[14] = v;
            }
            Update::Language(l) => self.detected = l,
        }
    }
    fn finish(&mut self, keep: bool) {
        if self.finishing {
            return;
        }
        self.cancel = !keep;
        self.finishing = true;
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(keep);
        }
        self.sync_menu();
    }
    fn complete(&mut self, result: anyhow::Result<String>, tx: &mut Tx) {
        self.stop = None;
        self.finishing = true;
        self.partial.clear();
        if self.cancel {
            self.committed.clear();
            if self.write.is_some() {
                platform::forget();
            }
            self.go(Page::Hidden, tx);
            return;
        }
        match result {
            Ok(text) if !text.trim().is_empty() => {
                self.committed = text;
                if self.insertion == Insert::Done {
                    self.insertion = platform::insert(&self.committed);
                }
                if self.insertion == Insert::Check {
                    self.sync_menu();
                    thread::spawn(|| {
                        thread::sleep(std::time::Duration::from_millis(180));
                        post(|s, tx| {
                            s.insertion = if platform::confirm() {
                                Insert::Done
                            } else {
                                Insert::Unconfirmed
                            };
                            s.present_result(tx);
                        });
                    });
                    return;
                }
                self.present_result(tx);
            }
            other => {
                if self.write.is_some() {
                    platform::forget();
                }
                // При сбое оставляем только подтверждённые слова, без автовставки.
                if !self.committed.trim().is_empty() {
                    self.insertion = Insert::Manual;
                    self.go(Page::Result, tx);
                    self.note = "Запись прервалась. Последние слова могли потеряться.".into();
                    return;
                }
                self.committed.clear();
                self.insertion = Insert::Done;
                self.go(Page::Result, tx);
                self.note = other
                    .err()
                    .map_or_else(|| "Речь не распознана".into(), |e| e.to_string());
            }
        }
    }
    fn present_result(&mut self, tx: &mut Tx) {
        platform::forget();
        if self.insertion == Insert::Done {
            self.committed.clear();
            self.go(Page::Hidden, tx);
        } else {
            self.go(Page::Result, tx);
        }
    }
}
fn post(f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
    if let Some(app) = APP.get() {
        app.update(f);
    }
}
extern "C" fn action(n: i32) {
    post(move |s, tx| match n {
        1 => s.toggle(tx),
        2 => s.status_click(tx),
        6 if s.page.preferences() => s.close(tx),
        9 if s.page == Page::Live || s.page.preferences() => s.back(tx),
        8 => {
            s.refresh_access(platform::trusted(), platform::set_hotkey);
            if s.idle_settings() {
                s.reposition(tx);
            }
            if s.trusted && s.insertion == Insert::Access {
                let note = "Доступ получен. Скопируйте этот текст, дальше вставка автоматическая.";
                if s.page == Page::Result {
                    s.note = note.into()
                }
                if s.return_note.is_some() {
                    s.return_note = Some(note.into())
                }
            }
            s.sync_menu();
        }
        4 if s.page == Page::Permission && platform::mic_permission() == 2 => s.toggle(tx),
        5 => {
            let selection = platform::captured();
            if s.page == Page::Keys && s.capturing {
                s.capturing = false;
                s.pending = selection;
                if s.pending.is_none() {
                    s.go(Page::Settings, tx);
                } else {
                    tx.focus("apply", true);
                }
            }
        }
        _ => (),
    });
}
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--pcm") {
        let lang = args.next().unwrap_or_else(|| "auto".into());
        let data = fs::read(args.next().expect("--pcm <код языка> <файл f32le 16000>"))?;
        let pcm: Vec<_> = data
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        println!("{}", speech::transcribe(&lang, &pcm)?);
        return Ok(());
    }
    let headless = std::env::args().any(|x| {
        matches!(
            x.as_str(),
            "--tree" | "--snap" | "--script" | "--list-scenes"
        )
    });
    let mut state = State::new();
    if !headless && std::env::args().any(|arg| arg == "--settings") {
        state.page = Page::Settings;
    }
    let spec = AppSpec {
        scenes: ui::SCENES,
        on_key: Some(|s: &mut State, k, tx| {
            if k.key == Key::Escape {
                s.back(tx);
                true
            } else {
                false
            }
        }),
        ..AppSpec::new("Молво", state.page.size(), State::new, ui::view)
    };
    let options = WindowOptions::default()
        .visible(headless || state.page != Page::Hidden)
        .transparent(true)
        .borderless(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0., 0.))
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(3)
                .collection_behavior(1 | 1 << 8)
                .shadow(true)
        });
    let app = App::new(spec)
        .color_scheme(state.config.theme.scheme())
        .with_state(state)
        .accessory()
        .window_options(options)
        .on_reopen(|s, _, tx| {
            if s.page == Page::Hidden {
                s.go(Page::Settings, tx);
            }
            true
        })
        .on_placement(State::placement)
        .on_ready(move |h| {
            if headless {
                return;
            }
            let p = h.placement();
            platform::init(action);
            post(move |s, tx| {
                if let Some(p) = p {
                    s.placement(p, tx);
                }
                s.reposition(tx);
                s.write = Some(config_writer());
                speech::prepare(s.selected());
                if s.page.preferences() {
                    s.menu_anchor = platform::menu_anchor();
                    s.reposition(tx);
                }
                s.autostart = platform::autostart();
                s.trusted = platform::trusted();
                s.shortcut = platform::set_hotkey(&s.config.key);
                if !s.shortcut
                    && !s.config.custom_key
                    && s.config.key == platform::Shortcut::default()
                    && platform::set_hotkey(&platform::Shortcut::fallback())
                {
                    s.config.key = platform::Shortcut::fallback();
                    s.shortcut = true;
                    s.save();
                }
                s.sync_menu();
                if !s.shortcut && s.page != Page::Languages {
                    s.go(Page::Settings, tx);
                    if !s.config.key.is_modifier() || s.trusted {
                        s.note = "Сочетание занято. Выберите другое".into();
                    }
                } else if s.page.preferences() {
                    s.reposition(tx);
                    if s.page == Page::Languages {
                        tx.focus("search", false);
                        platform::search_focus(true);
                    }
                }
            });
        });
    let _ = APP.set(app.handle());
    app.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    #[test]
    fn dictation_blurs_only_the_two_tinted_surfaces() {
        for dark in [true, false] {
            check_dictation_surfaces(dark);
        }
    }
    fn check_dictation_surfaces(dark: bool) {
        let mut s = State::new();
        s.config = Config::default();
        s.committed = "Привет!".into();
        let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(dark, 2.));
        for (page, position, height, card_y, controls_y) in [
            (Page::Live, 4, 116., 0., 74.),
            (Page::Live, 4, 350., 0., 308.),
            (Page::Result, 1, 142., 52., 0.),
        ] {
            rt.update(|s, tx| {
                s.page = page;
                s.config.position = position;
                s.text_height = height;
                s.reposition(tx);
            });
            rt.set_viewport((548., height), 2.);
            rt.frame(0.016);
            let nodes = rt.elements();
            let materials = rt.system_materials();
            assert_eq!(materials.len(), 2);
            for (key, rect) in [
                ("text-surface", [0., card_y, 548., height - 52.]),
                ("controls-surface", [72., controls_y, 404., 42.]),
            ] {
                let tint = nodes
                    .iter()
                    .find(|n| n.path.ends_with(&format!("/{key}/tint")))
                    .unwrap();
                assert_eq!(tint.rect, rect);
                assert_eq!(
                    tint.fill,
                    rune_kit::Kit::neutral(dark).c.bg_base.alpha(0.85)
                );
                assert_eq!(tint.opacity, 1.);
                assert!(
                    materials
                        .iter()
                        .any(|m| m.material == rune::SystemMaterial::Popover
                            && m.points(2.) == (rect.map(f64::from), f64::from(tint.radius)))
                );
            }
        }
        rt.set_system_reduced_transparency(true);
        rt.frame(0.016);
        assert!(rt.system_materials().is_empty());
        let nodes = rt.elements();
        for key in ["text-surface", "controls-surface"] {
            assert_eq!(
                nodes
                    .iter()
                    .find(|n| n.key.as_deref() == Some(key))
                    .unwrap()
                    .fill
                    .a,
                1.
            );
        }
        rt.set_system_reduced_transparency(false);
        rt.state.page = Page::Settings;
        rt.set_viewport(PREFS, 2.);
        rt.invalidate();
        rt.frame(0.016);
        assert!(rt.system_materials().is_empty());
    }
    #[test]
    fn wrapped_text_resizes_both_ways_without_shifting_the_controls() {
        let mut s = State::new();
        s.config = Config::default();
        s.page = Page::Live;
        s.committed = "Привет!".into();
        let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(true, 2.));
        let bottom = rt.state.frame()[1] + LIVE.1;
        for (count, height) in [(1, 116.), (3, 168.), (14, 350.), (2, 142.), (1, 116.)] {
            rt.state.committed = vec!["Проверяем диктовку"; count].join("\n");
            rt.invalidate();
            for _ in 0..4 {
                rt.frame(1. / 60.);
            }
            let [_, y, _, h] = rt.state.frame();
            assert_eq!(h, height);
            assert_eq!(y + h, bottom);
        }
    }
    #[test]
    fn result_keeps_note_and_dictation_visible_even_before_resize_and_after_settings() {
        let mut s = State::new();
        s.config = Config::default();
        s.page = Page::Live;
        s.insertion = Insert::NoField;
        let phrase = "Встретимся завтра в десять утра.";
        s.committed = phrase.into();
        let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(true, 2.));
        rt.frame(0.);
        let bottom = rt.state.frame()[1] + LIVE.1;
        rt.update(|s, tx| s.go(Page::Result, tx));
        let check = |rt: &mut Runtime<State>, height| {
            let [_, y, _, h] = rt.state.frame();
            assert_eq!(h, 142.);
            assert_eq!(y + h, bottom);
            rt.set_viewport((LIVE.0, height), 2.);
            rt.frame(0.016);
            let nodes = rt.elements();
            let note = nodes.iter().find(|e| e.role == "status").unwrap();
            let scroll = nodes
                .iter()
                .find(|e| e.key.as_deref() == Some("transcript"))
                .unwrap();
            let line = nodes
                .iter()
                .find(|e| e.text.as_deref() == Some(phrase))
                .unwrap();
            assert_eq!(note.text.as_deref(), Some(Insert::NoField.message()));
            assert!(!note.text_cut);
            let center = note.rect[1] + note.text_size.unwrap()[1] / 2.;
            assert_eq!(center, scroll.rect[1] - geometry::LINE / 2.);
            assert_eq!(scroll.rect, line.rect);
            assert_eq!(line.rect[3], geometry::LINE);
            assert!(line.rect[1] + line.rect[3] <= height - geometry::CONTROLS - geometry::GAP);
        };
        check(&mut rt, 116.);
        check(&mut rt, 142.);
        click(&mut rt, "settings");
        rt.set_viewport(PREFS, 2.);
        rt.frame(0.016);
        assert_eq!(rt.state.page, Page::Settings);
        rt.update(State::status_click);
        assert_eq!(rt.state.page, Page::Result);
        check(&mut rt, 116.);
        check(&mut rt, 142.);
    }
    #[test]
    fn result_without_dictation_centers_the_note_in_the_card() {
        let mut s = State::new();
        s.config = Config::default();
        s.page = Page::Result;
        s.note = "Речь не распознана".into();
        let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(true, 2.));
        rt.frame(0.);
        let note = rt
            .elements()
            .into_iter()
            .find(|e| e.role == "status")
            .unwrap();
        assert_eq!(rt.state.size(), LIVE);
        assert_eq!(note.rect[1] + note.text_size.unwrap()[1] / 2., 32.);
    }
    #[test]
    fn access_restores_fn_without_changing_preferences() {
        let mut s = State::new();
        let key = platform::Shortcut {
            code: 63,
            modifiers: 0,
        };
        s.config.key = key.clone();
        s.refresh_access(false, |_| unreachable!());
        assert!(!s.shortcut);
        s.refresh_access(true, |k| *k == key);
        assert!(s.shortcut && s.note.is_empty());
        s.refresh_access(true, |_| unreachable!());
        assert_eq!(s.config.key, key);
    }
    #[test]
    fn preference_roundtrip_preserves_physical_shortcuts() {
        let old: Config = serde_json::from_str(r#"{"lang":"uk","pause":15}"#).unwrap();
        assert!(old.auto_insert);
        assert!(serde_json::to_value(&old).unwrap().get("pause").is_none());
        for (code, modifiers) in [
            (0, 0),
            (0x31, 1 << 11),
            (0x3d, 0),
            (0x39, 0),
            (0x35, 0),
            (0x60, (1 << 8) | (1 << 9)),
        ] {
            let key = platform::Shortcut { code, modifiers };
            let c = Config {
                key: key.clone(),
                ..Config::default()
            };
            let restored: Config =
                serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
            assert_eq!(restored.key, key);
            assert!(!restored.key.label().is_empty());
            assert_eq!(key.is_plain(), matches!(code, 0 | 0x35));
        }
    }
    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Не найден {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }
    #[test]
    fn theme_follows_macos_until_overridden_and_saves_each_choice() {
        let mut s = State::new();
        s.page = Page::Settings;
        s.trusted = true;
        s.config = serde_json::from_str(r#"{"lang":"uk","auto_insert":false}"#).unwrap();
        assert_eq!(s.config.theme, Theme::System);
        let (save, saved) = mpsc::channel();
        s.write = Some(save);
        let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(true, 2.));
        let background = |rt: &mut Runtime<State>| {
            rt.frame(0.016);
            rt.settle_all();
            rt.frame(0.016);
            rt.elements()[0].fill
        };
        let dark = background(&mut rt);
        rt.set_system_dark(false);
        let light = background(&mut rt);
        assert_ne!(dark, light);
        for (key, theme, expected, system_dark) in [
            ("theme-dark", Theme::Dark, dark, false),
            ("theme-light", Theme::Light, light, true),
            ("theme-system", Theme::System, dark, true),
        ] {
            click(&mut rt, key);
            assert_eq!(background(&mut rt), expected);
            rt.set_system_dark(system_dark);
            assert_eq!(background(&mut rt), expected);
            let json = serde_json::to_vec(&saved.try_recv().unwrap()).unwrap();
            let restored: Config = serde_json::from_slice(&json).unwrap();
            assert_eq!(restored.theme, theme);
            assert_eq!(restored.lang, "uk");
            assert!(!restored.auto_insert);
        }
        rt.set_system_dark(false);
        assert_eq!(background(&mut rt), light);
    }
    #[test]
    fn settings_controls_change_only_the_chosen_preference() {
        for dark in [true, false] {
            let mut s = State::new();
            s.page = Page::Settings;
            s.config = Config::default();
            s.trusted = true;
            s.packs = HashSet::from(["en-ru-uk.tzf.gz".into()]);
            let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(dark, 2.));
            rt.frame(0.);
            click(&mut rt, "auto-insert");
            assert!(!rt.state.config.auto_insert);
            // Отдельно проверяем клик по самому переключателю, а не центру строки.
            let (_, y) = rt.find("auto-insert").unwrap();
            let x = PREFS.0 - 55.;
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert!(rt.state.config.auto_insert);
            click(&mut rt, "language");
            assert_eq!(rt.state.page, Page::Choices);
            rt.set_viewport(rt.state.size(), 2.);
            rt.frame(0.016);
            click(&mut rt, "select-en");
            assert_eq!(rt.state.selected(), "en");
            assert_eq!(rt.state.page, Page::Settings);
            rt.update(State::status_click);
            assert_eq!(rt.state.page, Page::Hidden);
        }
    }
    #[test]
    fn settings_toggle_and_result_return() {
        let mut s = State::new();
        s.page = Page::Hidden;
        let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(true, 2.));
        for page in [Page::Settings, Page::Hidden, Page::Settings] {
            rt.update(State::status_click);
            assert_eq!(rt.state.page, page);
        }
        rt.frame(0.016);
        click(&mut rt, "language");
        rt.update(State::status_click);
        assert_eq!(rt.state.page, Page::Hidden);
        rt.state.page = Page::Result;
        rt.state.committed = "Текст".into();
        rt.state.note = "Ошибка".into();
        rt.invalidate();
        rt.frame(0.016);
        click(&mut rt, "settings");
        rt.update(State::status_click);
        assert_eq!(rt.state.page, Page::Result);
        assert_eq!(rt.state.committed, "Текст");
        assert_eq!(rt.state.note, "Ошибка");
        rt.update(State::close);
        assert!(rt.state.confirm_delete);
        assert_eq!(rt.state.committed, "Текст");
        rt.update(State::dismiss);
        assert_eq!(rt.state.page, Page::Hidden);
        assert!(rt.state.committed.is_empty());
    }
    #[test]
    fn errors_keep_confirmed_text_but_cancel_discards_it() {
        for cancel in [false, true] {
            let mut s = State::new();
            s.page = Page::Live;
            s.progress(Update::Text("Получилось".into(), " может быть".into()));
            let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(true, 2.));
            if cancel {
                rt.update(State::back);
            } else {
                rt.update(State::status_click);
            }
            assert!(rt.state.finishing);
            rt.update(|s, tx| s.complete(Err(anyhow::anyhow!("Микрофон недоступен")), tx));
            assert!(rt.state.partial.is_empty());
            if cancel {
                assert!(rt.state.committed.is_empty());
                assert_eq!(rt.state.page, Page::Hidden);
            } else {
                assert_eq!(rt.state.committed, "Получилось");
                assert_eq!(rt.state.page, Page::Result);
                assert_eq!(rt.state.insertion, Insert::Manual);
                rt.update(State::status_click);
                assert!(rt.state.has_result());
            }
        }
    }
    #[test]
    fn selecting_a_pack_language_does_not_need_another_download() {
        let mut s = State::new();
        s.page = Page::Choices;
        s.packs = HashSet::from(["en-ru-uk.tzf.gz".into()]);
        let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(true, 2.));
        rt.frame(0.);
        let (x, y) = rt.find("select-uk").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.selected(), "uk");
        assert_eq!(rt.state.page, Page::Settings);
        assert!(rt.state.busy.is_none());
    }

    #[test]
    fn repeated_click_on_delete_keeps_text_and_requires_explicit_confirmation() {
        let mut s = State::new();
        s.page = Page::Result;
        s.committed = "Проверка".into();
        let mut rt = Runtime::new(s, ui::view, LIVE, Env::new(true, 2.));
        rt.frame(0.);
        let (x, y) = rt.find("close").unwrap();
        click(&mut rt, "close");
        assert!(rt.state.confirm_delete);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.committed, "Проверка");
        assert!(!rt.state.confirm_delete);
        click(&mut rt, "close");
        click(&mut rt, "erase");
        assert_eq!(rt.state.page, Page::Hidden);
        assert!(rt.state.committed.is_empty());
    }
    #[test]
    fn rows_expand_without_extra_pages_and_cancel_keeps_binding() {
        let mut s = State::new();
        s.page = Page::Settings;
        s.trusted = true;
        let key = s.config.key.clone();
        let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(true, 2.));
        rt.frame(0.);
        let (_, y) = rt.find("keys").unwrap();
        rt.pointer_down(50., y);
        rt.pointer_up(50., y);
        rt.frame(0.016);
        assert_eq!(rt.state.page, Page::Keys);
        assert!(rt.state.capturing);
        rt.set_viewport(rt.state.size(), 2.);
        rt.frame(0.016);
        click(&mut rt, "cancel");
        assert_eq!(rt.state.config.key, key);
        assert!(!rt.state.capturing);
        rt.state.devices = vec!["Тестовый микрофон".into()];
        click(&mut rt, "mic-choice");
        click(&mut rt, "device-0");
        assert_eq!(rt.state.config.mic, "Тестовый микрофон");
        assert_eq!(rt.state.page, Page::Settings);
    }
    #[test]
    fn catalog_opens_from_inline_picker_and_filters_packages_by_code() {
        let mut s = State::new();
        s.page = Page::Settings;
        s.trusted = true;
        s.packs = HashSet::from(["en-ru-uk.tzf.gz".into()]);
        let mut rt = Runtime::new(s, ui::view, PREFS, Env::new(true, 2.));
        rt.frame(0.);
        click(&mut rt, "language");
        rt.set_viewport(rt.state.size(), 2.);
        rt.frame(0.016);
        click(&mut rt, "more-languages");
        assert_eq!(rt.state.page, Page::Languages);
        rt.update(|s, _| {
            s.query.replace_text_recorded("uk");
        });
        rt.frame(0.016);
        assert!(rt.find("remove-uk").is_some());
        assert!(rt.find("remove-ru").is_none());
        click(&mut rt, "remove-uk");
        assert_eq!(rt.state.page, Page::Delete("uk"));
        click(&mut rt, "cancel");
        assert_eq!(rt.state.query.text, "uk");
        rt.update(State::back);
        assert!(rt.state.query.text.is_empty());
    }
}
