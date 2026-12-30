//! Системные действия выполняет главный поток Rune. Проверки разрешений не вызывают диалогов.

use std::ffi::{CStr, c_char};

unsafe extern "C" {
    fn pthread_main_np() -> i32;
    fn molvi_init(callback: extern "C" fn(i32));
    fn molvi_menu(json: *const c_char);
    fn molvi_menu_anchor(out: *mut f64) -> bool;
    fn molvi_set_hotkey(code: u16, modifiers: u32) -> bool;
    fn molvi_search_focus(focus: bool);
    fn molvi_capture();
    fn molvi_cancel_capture();
    fn molvi_captured(code: *mut u16, modifiers: *mut u32) -> bool;
    fn molvi_autostart() -> bool;
    fn molvi_set_autostart(on: bool) -> bool;
    fn molvi_trusted() -> bool;
    fn molvi_request_access();
    fn molvi_target() -> i32;
    fn molvi_forget();
    fn molvi_confirm() -> bool;
    fn molvi_insert(bytes: *const u8, length: usize) -> i32;
    fn molvi_copy(bytes: *const u8, length: usize) -> bool;
    fn molvi_mic_permission() -> i32;
    fn molvi_request_mic();
    fn molvi_open_mic_settings();
    fn molvi_system_language(buffer: *mut c_char, capacity: usize);
}

// Удерживаемые ARC объекты и обработчик Carbon не разделяются между потоками.
fn main_thread() {
    assert_ne!(
        unsafe { pthread_main_np() },
        0,
        "ожидался главный поток macOS"
    );
}

/// События: 1 — диктовка, 2 — настройки, 3 — выход, 4 — ответ о микрофоне,
/// 5 — конец захвата клавиш, 6 — клик снаружи, 8 — доступ, 9 — Escape.
pub fn init(callback: extern "C" fn(i32)) {
    main_thread();
    unsafe { molvi_init(callback) }
}

pub fn menu(data: serde_json::Value) {
    main_thread();
    let json = std::ffi::CString::new(data.to_string()).expect("JSON без NUL");
    unsafe { molvi_menu(json.as_ptr()) }
}
pub fn menu_anchor() -> Option<[f32; 4]> {
    main_thread();
    let mut out = [0.; 4];
    unsafe { molvi_menu_anchor(out.as_mut_ptr()) }.then(|| out.map(|v| v as f32))
}

/// Физический virtual key code и маска Carbon, независимо от активной раскладки.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub code: u16,
    pub modifiers: u32,
}

const COMMAND: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;
const FUNCTION: u32 = 1 << 17;

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            code: 0x31,
            modifiers: OPTION,
        }
    }
}

impl Shortcut {
    pub fn fallback() -> Self {
        Self {
            code: 0x31,
            modifiers: CONTROL | OPTION,
        }
    }

    pub fn is_modifier(&self) -> bool {
        matches!(self.code, 0x36..=0x3f)
    }

    /// Без модификаторов Carbon резервирует саму клавишу во всех приложениях.
    pub fn is_plain(&self) -> bool {
        self.modifiers == 0 && !self.is_modifier()
    }

    pub fn label(&self) -> String {
        let keys = self.keycaps();
        match keys.split_last() {
            Some((main, [])) => main.clone(),
            Some((main, modifiers)) => format!("{} {main}", modifiers.concat()),
            None => String::new(),
        }
    }
    pub fn keycaps(&self) -> Vec<String> {
        // Физические позиции ANSI, ISO и JIS из HIToolbox/Events.h. Не сохраняем текст события.
        #[rustfmt::skip]
        const NAMES: [&str; 128] = [
            /* 00 */ "A", "S", "D", "F", "H", "G", "Z", "X",
            /* 08 */ "C", "V", "§", "B", "Q", "W", "E", "R",
            /* 10 */ "Y", "T", "1", "2", "3", "4", "6", "5",
            /* 18 */ "=", "9", "7", "−", "8", "0", "]", "O",
            /* 20 */ "U", "[", "I", "P", "Return", "L", "J", "'",
            /* 28 */ "K", ";", "\\", ",", "/", "N", "M", ".",
            /* 30 */ "Tab", "Space", "`", "Delete", "Enter", "Escape", "Правый ⌘", "Левый ⌘",
            /* 38 */ "Левый ⇧", "Caps Lock", "Левый ⌥", "Левый ⌃", "Правый ⇧", "Правый ⌥", "Правый ⌃", "Fn",
            /* 40 */ "F17", "Num .", "", "Num ×", "", "Num +", "", "Clear",
            /* 48 */ "Громче", "Тише", "Без звука", "Num /", "Num Enter", "", "Num −", "F18",
            /* 50 */ "F19", "Num =", "Num 0", "Num 1", "Num 2", "Num 3", "Num 4", "Num 5",
            /* 58 */ "Num 6", "Num 7", "F20", "Num 8", "Num 9", "¥", "_", "Num ,",
            /* 60 */ "F5", "F6", "F7", "F3", "F8", "F9", "英数", "F11",
            /* 68 */ "かな", "F13", "F16", "F14", "", "F10", "Menu", "F12",
            /* 70 */ "", "F15", "Help", "Home", "Page Up", "⌦", "F4", "End",
            /* 78 */ "F2", "Page Down", "F1", "←", "→", "↓", "↑", "",
        ];
        let mut keys = Vec::new();
        for (mask, symbol) in [
            (FUNCTION, "Fn"),
            (CONTROL, "⌃"),
            (OPTION, "⌥"),
            (SHIFT, "⇧"),
            (COMMAND, "⌘"),
        ] {
            if self.modifiers & mask != 0 {
                keys.push(symbol.to_string());
            }
        }
        keys.push(match NAMES.get(usize::from(self.code)).copied() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("Клавиша {}", self.code),
        });
        keys
    }
}

/// При конфликте или отсутствии доступа для одиночного модификатора сохраняет
/// прежнюю привязку. Никогда не запрашивает разрешения самостоятельно.
pub fn set_hotkey(key: &Shortcut) -> bool {
    main_thread();
    unsafe { molvi_set_hotkey(key.code, key.modifiers) }
}

pub fn search_focus(focus: bool) {
    main_thread();
    unsafe { molvi_search_focus(focus) }
}

pub fn capture() {
    main_thread();
    unsafe { molvi_capture() }
}

pub fn cancel_capture() {
    main_thread();
    unsafe { molvi_cancel_capture() }
}

/// Забирает результат один раз. Отмена и потеря фокуса возвращают None.
pub fn captured() -> Option<Shortcut> {
    main_thread();
    let (mut code, mut modifiers) = (0, 0);
    unsafe { molvi_captured(&mut code, &mut modifiers) }.then_some(Shortcut { code, modifiers })
}

pub fn autostart() -> bool {
    unsafe { molvi_autostart() }
}

pub fn set_autostart(on: bool) -> bool {
    unsafe { molvi_set_autostart(on) }
}

pub fn trusted() -> bool {
    unsafe { molvi_trusted() }
}

pub fn request_access() {
    main_thread();
    unsafe { molvi_request_access() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insert {
    Done,
    Access,
    NoField,
    Protected,
    Changed,
    Unsupported,
    Check,
    Unconfirmed,
    Manual,
}
impl Insert {
    fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Done,
            1 => Self::Access,
            2 => Self::NoField,
            3 => Self::Protected,
            4 => Self::Changed,
            5 => Self::Unsupported,
            6 => Self::Check,
            _ => Self::Unconfirmed,
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Done => "",
            Self::Access => match system_language().as_str() {
                "ru" => "Включите «Молво» в разделе «Универсальный доступ».",
                "en" => "Включите «Молво» в разделе Accessibility.",
                _ => "Для автовставки разрешите управление Mac.",
            },
            Self::NoField => "Не найдено поле ввода. Скопируйте текст вручную.",
            Self::Protected => "В защищённые поля текст не вставляется.",
            Self::Changed => "Поле или позиция курсора изменились. Текст не вставлен.",
            Self::Unsupported => "Редактор не поддерживает автовставку. Скопируйте текст.",
            Self::Check => "Проверяю вставку…",
            Self::Unconfirmed => "Проверьте текст в редакторе: вставку не удалось подтвердить.",
            Self::Manual => "Автовставка выключена.",
        }
    }
}
pub fn target() -> Insert {
    main_thread();
    Insert::from_code(unsafe { molvi_target() })
}
pub fn forget() {
    main_thread();
    unsafe { molvi_forget() }
}
pub fn insert(text: &str) -> Insert {
    main_thread();
    Insert::from_code(unsafe { molvi_insert(text.as_ptr(), text.len()) })
}
pub fn confirm() -> bool {
    main_thread();
    unsafe { molvi_confirm() }
}
pub fn copy(text: &str) -> bool {
    main_thread();
    unsafe { molvi_copy(text.as_ptr(), text.len()) }
}

/// 0 — ещё не запрошено, 1 — запрещено или ограничено, 2 — разрешено.
pub fn mic_permission() -> i32 {
    unsafe { molvi_mic_permission() }
}

pub fn request_mic() {
    main_thread();
    unsafe { molvi_request_mic() }
}

pub fn open_mic_settings() {
    main_thread();
    unsafe { molvi_open_mic_settings() }
}

/// Основной код первого предпочитаемого языка без региона, например `ru`.
pub fn system_language() -> String {
    let mut buffer = [0; 16];
    // getCString записывает завершающий ноль; при ошибке мост возвращает пустую строку.
    unsafe {
        molvi_system_language(buffer.as_mut_ptr(), buffer.len());
        CStr::from_ptr(buffer.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}
