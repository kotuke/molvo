use super::*;
use rune::{
    ColorSpan, Cx, El, Icon, ScrollSpec, SystemMaterial, col, el, icon, row, text,
    tok::{self, radius, space::*, type_},
};
use rune_kit::{
    Button, ButtonVariant as B, ControlSize, IconButton, IconButtonVariant as I, Keybind, Kit,
    Progress, SegmentedControl, Switch, glyphs,
};

type Scene = (&'static str, fn(&mut State));
pub const SCENES: &[Scene] = &[
    ("microphones", |s| {
        s.page = Page::Microphones;
        s.trusted = true;
        s.devices = vec!["Микрофон MacBook Pro".into(), "AirPods Pro".into()];
    }),
    ("delete", |s| s.page = Page::Delete("ru")),
    ("permission", |s| s.page = Page::Permission),
    ("download", |s| {
        s.page = Page::Languages;
        s.busy = Some(("tr-az.tzf.gz", 42));
    }),
    ("settings", |s| {
        s.page = Page::Settings;
        s.trusted = true;
    }),
    ("denied", |s| {
        s.page = Page::Settings;
        s.trusted = false;
        s.shortcut = false;
    }),
    ("denied-ru", |s| {
        s.page = Page::Settings;
        s.trusted = false;
        s.shortcut = false;
        s.os = "ru".into();
    }),
    ("choices", |s| {
        s.page = Page::Choices;
        s.trusted = true;
    }),
    ("first", |s| {
        s.page = Page::Languages;
        s.packs.clear();
    }),
    ("discard", |s| {
        s.page = Page::Result;
        s.committed = "Встретимся завтра.".into();
        s.confirm_delete = true;
    }),
    ("access", |s| {
        s.page = Page::Result;
        s.insertion = Insert::Access;
        s.note = s.insertion.message().into();
        s.committed = "Текст диктовки можно скопировать вручную. ".repeat(18);
    }),
    ("custom", |s| {
        s.page = Page::Settings;
        s.config.lang = "uk".into();
        s.config.mic = "Внешний микрофон с очень длинным названием устройства".into();
        s.autostart = true;
        s.trusted = true;
        s.shortcut = false;
        s.note = "Сочетание занято. Выберите другое".into();
    }),
    ("keys", |s| {
        s.page = Page::Keys;
        s.trusted = true;
        s.capturing = true;
    }),
    ("plain", |s| {
        s.page = Page::Keys;
        s.trusted = true;
        s.pending = Some(platform::Shortcut {
            code: 0,
            modifiers: 0,
        });
    }),
    ("short", |s| {
        s.page = Page::Live;
        s.committed = "Всем привет!".into();
    }),
    ("long", |s| {
        s.page = Page::Live;
        s.committed = "Длинная проверочная фраза с переносами. ".repeat(25);
    }),
    ("languages", |s| s.page = Page::Languages),
    ("live", |s| {
        s.page = Page::Live;
        s.ready = true;
        s.detected = "ru".into();
        s.committed="Всем привет! Это небольшая модель искусственного интеллекта, которая работает на процессоре.".into();
        s.partial = " Я сейчас буду говорить, чтобы посмотреть, как она работает.".into();
        s.levels = [
            0.2, 0.1, 0.3, 0.2, 0.5, 0.6, 0.4, 0.8, 0.55, 0.3, 0.5, 0.35, 0.2, 0.1, 0.2,
        ];
    }),
    ("no-field", |s| {
        s.page = Page::Result;
        s.insertion = Insert::NoField;
        s.note = s.insertion.message().into();
        s.committed = "Встретимся завтра в десять утра.".into();
    }),
    ("result", |s| {
        s.page = Page::Result;
        s.committed = "Текст диктовки можно скопировать вручную.".into();
        s.note = "Поле или позиция курсора изменились. Текст не вставлен.".into();
    }),
];
macro_rules! glyphs { ($($id:ident=$file:literal),*)=>{$(static $id:Icon=Icon::svg($file,include_str!(concat!("../icons/",$file,".svg")));)*} }
glyphs!(
    SETTINGS = "sliders-horizontal",
    TRASH = "trash-2",
    DOWNLOAD = "download"
);

#[path = "catalog_ui.rs"]
mod catalog_ui;
struct Ui {
    k: Kit,
    hair: f32,
    reduce_transparency: bool,
}

fn action(title: &str, variant: B, press: impl Fn(&mut State, &mut Tx) + 'static) -> Button {
    Button::new(title)
        .variant(variant)
        .control_size(ControlSize::Large)
        .on_press(press)
}
fn tool(
    title: &str,
    glyph: &'static Icon,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> IconButton {
    IconButton::new(glyph)
        .label(title)
        .help(title)
        .variant(I::Ghost)
        .control_size(ControlSize::Large)
        .on_press(press)
}
fn caps(key: &platform::Shortcut, k: &Kit) -> El {
    let binding = Keybind::new(&key.keycaps()).keep_case();
    // Длинное сочетание показываем целиком на одной плашке, не сдвигая стрелку.
    if binding.measure_width(k) > 180. {
        Keybind::new(&[key.label()]).keep_case().build(k)
    } else {
        binding.build(k)
    }
}
impl Ui {
    fn body(&self, value: impl Into<String>) -> El {
        text(value.into())
            .font(type_::BODY)
            .color(self.k.c.text_base)
    }
    fn hint(&self, value: impl Into<String>) -> El {
        text(value.into())
            .font(self.k.ty.text_xsmall)
            .color(self.k.c.text_muted)
    }
    fn surface(&self, base: El) -> El {
        base.fill(self.k.c.bg_base)
            .radius(radius::LG)
            .border(self.hair, self.k.c.border_base)
    }
    fn dictation_surface(&self, key: &'static str, content: El) -> El {
        if self.reduce_transparency {
            return self.surface(content).key(key);
        }
        // На macOS материал заменяет собственную заливку узла. Оставляем её
        // непрозрачной для режима без эффектов, а оттенок рисуем поверх размытия.
        el().key(key)
            .radius(radius::LG)
            .fill(self.k.c.bg_base)
            .system_material(SystemMaterial::Popover)
            .child(
                self.surface(content)
                    .key("tint")
                    .w_full()
                    .h_full()
                    .fill(self.k.c.bg_base.alpha(0.85)),
            )
    }
    fn window(&self) -> El {
        col()
            .fill(self.k.c.page)
            .radius(radius::LG)
            .border(self.hair, self.k.c.border_strong)
    }
    fn header(&self, name: &str, back: bool) -> El {
        let k = &self.k;
        let mut h = row().w_full().h(40.).center_y().gap(S2);
        if back {
            h = h.child(
                tool("Назад", &glyphs::CHEVRON_LEFT, State::back)
                    .build(k)
                    .key("back"),
            );
        }
        h.child(
            row()
                .grow(1.)
                .h(28.)
                .center_y()
                .on_drag(State::drag)
                .child(text(name).font(k.ty.body_medium).color(k.c.text_strong)),
        )
        .child(
            tool("Закрыть", k.glyph.close, State::close)
                .build(k)
                .key("close"),
        )
    }
    fn section(&self, title: &str, items: impl IntoIterator<Item = El>) -> El {
        let t = tok::theme(self.k.dark);
        let list = self
            .surface(col())
            .w_full()
            .padding(S1)
            .shadow(1., 2., t.shadow)
            .shadow(8., 24., t.shadow_soft)
            .children(items);
        col()
            .role("group")
            .label(title)
            .w_full()
            .gap(S2)
            .child(
                text(title)
                    .font(type_::SECTION)
                    .color(t.text_secondary)
                    .ml(S3),
            )
            .child(list)
    }
    fn line(&self, title: &str, control: El) -> El {
        row()
            .w_full()
            .h(42.)
            .px(S3)
            .center_y()
            .justify_between()
            .gap(S2)
            .child(self.body(title))
            .child(control)
    }
    fn theme(&self, s: &State) -> El {
        const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
        let selected = THEMES.iter().position(|theme| *theme == s.config.theme);
        let picker = SegmentedControl::new(&["Системная", "Светлая", "Тёмная"], selected)
            .label("Тема")
            .key("theme")
            .segment_key(0, "theme-system")
            .segment_key(1, "theme-light")
            .segment_key(2, "theme-dark")
            .fit()
            .on_pick(|s: &mut State, index, tx| {
                s.config.theme = THEMES[index];
                tx.set_color_scheme(s.config.theme.scheme());
                s.save();
            });
        self.line("Тема", picker.build(&self.k))
    }
    fn position(&self, s: &State) -> El {
        let k = &self.k;
        let names = [
            "Сверху слева",
            "Сверху по центру",
            "Сверху справа",
            "Снизу слева",
            "Снизу по центру",
            "Снизу справа",
        ];
        let mut grid = col()
            .fill(k.c.layer_02)
            .padding(S1)
            .gap(S1)
            .radius(k.radius.lg);
        for (r, names) in names.chunks(3).enumerate() {
            let mut strip = row().gap(S1);
            for (i, name) in names.iter().enumerate() {
                let n = r * 3 + i;
                let active = s.config.position == n && s.config.anchor.is_none();
                let mark = el().size(19., 4.).radius(k.radius.xs).fill(if active {
                    k.c.bg_accent
                } else {
                    k.c.icon_muted
                });
                let button = IconButton::from_el(mark)
                    .variant(if active { I::Neutral } else { I::Ghost })
                    .label(*name)
                    .help(*name)
                    .size_px(38., 24.)
                    .pressed(active)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.config.anchor = None;
                        s.config.position = n;
                        s.save();
                        s.reposition(tx)
                    });
                strip = strip.child(button.build(k).key(format!("place-{n}")));
            }
            grid = grid.child(strip);
        }
        row()
            .w_full()
            .h(72.)
            .px(S3)
            .center_y()
            .justify_between()
            .child(
                col()
                    .gap(S1)
                    .child(self.body("Положение окна"))
                    .child(self.hint(if s.config.anchor.is_some() {
                        "Своё положение"
                    } else {
                        names[s.config.position]
                    })),
            )
            .child(grid)
    }
    fn switch_row(
        &self,
        key: &str,
        title: &str,
        checked: bool,
        flip: fn(&mut State, &mut Tx),
    ) -> El {
        let k = &self.k;
        let switch = Switch::new(checked)
            .label(title)
            .hide_label()
            .build(k)
            .a11y_hidden()
            .focusable(false);
        self.line(title, switch)
            .key(key)
            .label(title)
            .role("switch")
            .checked(checked)
            .radius(k.radius.md)
            .hover(k.c.hover)
            .press(k.c.pressed)
            .focusable(true)
            .on_press(flip)
    }
    fn expand(&self, s: &State, key: &str, label: &str, value: &str, page: Page) -> El {
        let k = &self.k;
        let content = if page == Page::Keys {
            caps(&s.config.key, k)
        } else {
            self.body(value).max_w(214.).truncate()
        };
        let glyph = if page == Page::Microphones {
            k.glyph.chevron_down
        } else {
            &glyphs::CHEVRON_RIGHT
        };
        self.line(
            label,
            row()
                .gap(S2)
                .center_y()
                .child(content)
                .child(icon(glyph, 14.).color(k.c.icon_muted)),
        )
        .key(key)
        .role("button")
        .label(format!("{label}: {value}"))
        .help(value)
        .focusable(true)
        .radius(k.radius.md)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if s.page == page {
                s.back(tx);
                return;
            }
            if page == Page::Keys {
                s.start_capture(tx);
                return;
            }
            s.go(page, tx);
            if page == Page::Microphones && s.write.is_some() {
                thread::spawn(|| {
                    let devices = speech::devices();
                    post(move |s, tx| {
                        s.devices = devices;
                        if s.page == Page::Microphones {
                            s.reposition(tx);
                        }
                    });
                });
            }
        })
    }
    fn settings(&self, s: &State) -> El {
        let k = &self.k;
        let mic = if s.config.mic.is_empty() {
            "Системный"
        } else {
            &s.config.mic
        };
        let lang = if s.available(s.selected()) {
            s.language_name()
        } else {
            "Выбрать язык…"
        };
        let mut items = vec![self.expand(
            s,
            "keys",
            "Клавиша диктовки",
            &s.config.key.label(),
            Page::Keys,
        )];
        if s.page == Page::Keys {
            items.push(self.keys(s));
        }
        items.push(self.expand(s, "language", "Язык речи", lang, Page::Choices));
        if s.page == Page::Choices {
            items.push(self.choices(s));
        }
        items.push(self.expand(s, "mic-choice", "Микрофон", mic, Page::Microphones));
        if s.page == Page::Microphones {
            items.push(self.microphones(s));
        }
        items.push(self.switch_row(
            "auto-insert",
            "Вставлять текст в поле",
            s.config.auto_insert,
            |s, tx| {
                s.config.auto_insert = !s.config.auto_insert;
                s.save();
                s.reposition(tx);
            },
        ));
        let start = self.switch_row(
            "autostart",
            "Запускать при входе в macOS",
            s.autostart,
            |s, _| {
                s.note = if platform::set_autostart(!s.autostart) {
                    String::new()
                } else {
                    match s.os.as_str() {
                        "ru" => "Проверьте раздел «Объекты входа и расширения».",
                        "en" => "Проверьте раздел Login Items & Extensions.",
                        _ => "Проверьте автозапуск в настройках macOS.",
                    }
                    .into()
                };
                s.autostart = platform::autostart();
            },
        );
        let mut body = col().w_full().gap(16.);
        if s.access_needed() {
            let target = match s.os.as_str() {
                "ru" => "в разделе «Универсальный доступ»",
                "en" => "в разделе Accessibility",
                _ => "в настройках macOS",
            };
            let reason = match (s.config.key.is_modifier(), s.config.auto_insert) {
                (true, true) => format!("Для {} и автовставки", s.config.key.label()),
                (true, false) => format!("Для {}", s.config.key.label()),
                _ => "Для автовставки".into(),
            };
            body = body.child(
                row()
                    .w_full()
                    .h(46.)
                    .px(S3)
                    .center_y()
                    .gap(S2)
                    .child(
                        self.hint(format!("{reason} включите «Молво» {target}."))
                            .color(k.c.warning.fg)
                            .role("status")
                            .wrap()
                            .grow(1.)
                            .min_w(0.),
                    )
                    .child(
                        action("Открыть…", B::Neutral, |_, _| {
                            platform::request_access()
                        })
                        .help(format!("Открыть настройки доступа {target}"))
                        .build(k)
                        .key("access"),
                    ),
            );
        }
        body = body
            .child(self.section("Диктовка", items))
            .child(self.section("Приложение", [self.theme(s), self.position(s), start]));
        let head = row()
            .w_full()
            .h(40.)
            .center_y()
            .justify_between()
            .child(
                text("Настройки Молво")
                    .font(k.ty.body_medium)
                    .color(k.c.text_strong),
            )
            .child(
                action(
                    if s.has_result() {
                        "Вернуться к тексту"
                    } else {
                        "Начать диктовку"
                    },
                    B::Contrast,
                    State::toggle,
                )
                .disabled(s.capturing || s.removing)
                .build(k)
                .key("record"),
            );
        let footer = if !s.note.is_empty() {
            self.hint(&s.note).color(k.c.warning.fg).role("status")
        } else {
            self.hint("Распознавание на этом Mac")
        };
        let bottom = row()
            .w_full()
            .center_y()
            .h(34.)
            .gap(S1)
            .child(footer.grow(1.).truncate().ml(S2))
            .child(
                action("Завершить Молво", B::Ghost, |s, tx| {
                    if !s.has_result() && s.busy.is_none() {
                        tx.quit();
                    }
                })
                .disabled(s.has_result() || s.busy.is_some())
                .build(k)
                .key("quit"),
            );
        col()
            .grow(1.)
            .w_full()
            .gap(S2)
            .child(head)
            .child(
                col()
                    .key("preferences")
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .child(body),
            )
            .child(bottom)
    }
    fn choices(&self, s: &State) -> El {
        let k = &self.k;
        let count = s.installed_languages().count();
        let mut inner = col().w_full();
        if count > 1 || s.config.lang == "auto" && count > 0 {
            inner = inner
                .child(
                    self.option(
                        "Автоматически",
                        s.selected() == "auto",
                        |s, tx| s.choose("auto", tx),
                    )
                    .disabled(s.removing)
                    .build(k)
                    .key("auto")
                    .w_full()
                    .h(30.),
                )
                .child(
                    self.hint("Определять язык один раз в начале диктовки")
                        .ml(S3)
                        .h(20.),
                );
        }
        let mut options = col()
            .w_full()
            .h(34. * count.min(5) as f32)
            .scroll(ScrollSpec::default());
        for l in s.installed_languages() {
            options = options.child(
                self.option(&l.name, s.selected() == l.code, move |s, tx| {
                    s.choose(&l.code, tx)
                })
                .disabled(s.removing)
                .build(k)
                .key(format!("select-{}", l.code))
                .w_full()
                .h(34.),
            );
        }
        inner
            .child(options)
            .child(
                action("Языки и загрузки…", B::Ghost, |s, tx| {
                    s.go(Page::Languages, tx)
                })
                .build(k)
                .key("more-languages")
                .h(32.),
            )
            .fill(k.c.layer_02)
            .radius(k.radius.md)
    }
    fn option(&self, name: &str, on: bool, f: impl Fn(&mut State, &mut Tx) + 'static) -> Button {
        let label = name.to_owned();
        let mut btn = action(name, B::Ghost, f)
            .pressed(on)
            .label_with(move |font, ink| text(label).font(font).color(ink).grow(1.).truncate());
        if on {
            btn = btn.trailing(icon(self.k.glyph.check, 16.).color(self.k.c.icon_accent));
        }
        btn
    }
    fn microphones(&self, s: &State) -> El {
        let mut devices = col()
            .fill(self.k.c.layer_02)
            .radius(self.k.radius.md)
            .w_full()
            .padding(S1)
            .h(42. + 34. * s.devices.len().min(4) as f32)
            .scroll(ScrollSpec::default());
        for (i, name) in std::iter::once("")
            .chain(s.devices.iter().map(String::as_str))
            .enumerate()
        {
            let (key, title) = if i == 0 {
                ("default-mic".into(), "Системный микрофон")
            } else {
                (format!("device-{}", i - 1), name)
            };
            let value = name.to_owned();
            let button = self.option(title, s.config.mic == name, move |s, tx| {
                s.config.mic.clone_from(&value);
                s.save();
                s.back(tx)
            });
            devices = devices.child(button.build(&self.k).key(key).w_full().h(34.));
        }
        devices
    }
    fn keys(&self, s: &State) -> El {
        let k = &self.k;
        // Перехват физического кода остаётся в AppKit: нужны и одиночные модификаторы.
        let field = if let Some(key) = &s.pending {
            caps(key, k)
        } else if s.capturing {
            self.body("Нажмите клавишу или сочетание…")
        } else {
            action("Записать нажатие", B::Neutral, State::start_capture)
                .build(k)
                .key("capture")
        };
        let detail = match &s.pending {
            Some(key) if key.is_plain() => {
                "Одна клавиша заменит своё обычное действие во всех приложениях."
            }
            Some(key) if key.code == 0x39 => "Caps Lock продолжит переключать регистр.",
            Some(key) if key.is_modifier() && !s.trusted => match s.os.as_str() {
                "ru" => "Нужен доступ в разделе «Универсальный доступ».",
                "en" => "Нужен доступ в разделе Accessibility.",
                _ => "Нужно разрешение на управление Mac.",
            },
            Some(_) => "Клавиша будет начинать и завершать диктовку.",
            None => "Можно назначить одну клавишу, например Fn, или сочетание.",
        };
        let mut buttons = row()
            .w_full()
            .center_y()
            .gap(S2)
            .child(
                action("Отмена", B::Neutral, State::back)
                    .build(k)
                    .key("cancel"),
            )
            .child(el().grow(1.));
        if s.pending.is_some() {
            buttons = buttons
                .child(
                    action("Записать заново", B::Ghost, State::start_capture)
                        .build(k)
                        .key("again"),
                )
                .child(
                    action("Сохранить", B::Contrast, State::apply_key)
                        .build(k)
                        .key("apply"),
                );
        }
        col()
            .w_full()
            .padding(S2)
            .gap(S2)
            .fill(k.c.layer_02)
            .radius(k.radius.md)
            .child(
                self.surface(row())
                    .key("binding")
                    .w_full()
                    .h(42.)
                    .center()
                    .child(field),
            )
            .child(self.hint(detail).wrap().w_full())
            .child(buttons)
    }
    fn transcript(&self, s: &State, height: f32) -> El {
        let k = &self.k;
        let mut content = col()
            .key("lines")
            .w_full()
            .min_h(geometry::LINE)
            .justify_center()
            .on_layout_tx(State::fit_text);
        let mut all = format!("{}{}", s.committed, s.partial);
        if all.is_empty() && s.page == Page::Live {
            all = if s.finishing {
                "Завершаю…"
            } else if s.ready {
                "Говорите…"
            } else {
                "Подключаю микрофон…"
            }
            .into();
        }
        let end = all.len() as u32;
        let line = text(all)
            .font(tok::TextStyle {
                size: 18.,
                line_height: geometry::LINE,
                ..k.ty.body_medium
            })
            .color(k.c.text_base)
            .w_full()
            .wrap()
            .color_spans_shared(
                vec![ColorSpan::new(
                    s.committed.len() as u32,
                    end,
                    k.c.text_muted,
                )]
                .into(),
            );
        if !s.note.is_empty() && end == 0 {
            content = content.child(self.hint(&s.note).role("status").w_full().wrap());
        }
        if end > 0 {
            content = content.child(line);
        }
        // Пока окно ещё не изменило размер, отдаём отступы первой строке диктовки.
        let status = s.note_height();
        let spare = height - geometry::CONTROLS - geometry::GAP - status - geometry::LINE;
        let mut card = col()
            .px(geometry::PADDING)
            .py((spare / 2.).clamp(0., geometry::PADDING));
        if status > 0. {
            card = card.child(
                row()
                    .w_full()
                    .h(status)
                    .center_y()
                    .child(self.hint(&s.note).role("status").w_full().truncate()),
            );
        }
        let card = card.child(
            col()
                .key("transcript")
                .grow(1.)
                .min_h(0.)
                .w_full()
                .scroll(ScrollSpec::stick_bottom())
                .child(content),
        );
        let mut controls = row().px(S2).gap(S2).center_y();
        if s.page == Page::Live {
            let mut wave = row().grow(1.).h(28.).gap(3.).center().on_drag(State::drag);
            for v in s.levels {
                wave = wave.child(
                    el().size(3., 5. + v * 21.)
                        .radius(k.radius.xs)
                        .fill(k.c.icon_base),
                );
            }
            if s.finishing {
                wave = row().grow(1.).center().child(
                    self.hint(if s.insertion == Insert::Check {
                        "Проверяю вставку…"
                    } else {
                        "Завершаю…"
                    })
                    .role("status"),
                );
            }
            controls = controls
                .child(
                    action("Завершить", B::Contrast, |s, _| s.finish(true))
                        .disabled(s.finishing)
                        .build(k)
                        .w(116.)
                        .key("finish"),
                )
                .child(wave.key("meter"))
                .child(
                    self.hint(code(&s.detected).to_uppercase())
                        .key("language-code"),
                )
                .child(
                    action("Отмена", B::Ghost, |s, _| s.finish(false))
                        .disabled(s.finishing)
                        .build(k)
                        .key("cancel-record"),
                );
        } else if s.confirm_delete {
            // Повторный клик в прежней точке отменяет удаление, а не подтверждает его.
            controls = controls
                .child(row().center().grow(1.).child(self.body("Удалить текст?")))
                .child(
                    action("Удалить", B::Danger, State::dismiss)
                        .build(k)
                        .key("erase"),
                )
                .child(
                    action("Вернуться", B::Neutral, State::back)
                        .build(k)
                        .key("keep"),
                );
        } else {
            if !s.committed.is_empty() {
                controls = controls.child(
                    action("Скопировать", B::Contrast, |s, tx| {
                        if s.copy_after.is_some_and(|t| std::time::Instant::now() < t) {
                            return;
                        }
                        if platform::copy(&s.committed) {
                            s.dismiss(tx);
                        } else {
                            s.note = "Не удалось скопировать. Попробуйте ещё раз.".into();
                            s.reposition(tx);
                        }
                    })
                    .build(k)
                    .w(116.)
                    .key("copy"),
                );
            }
            let id = if !s.detected.is_empty() {
                code(&s.detected).to_uppercase()
            } else {
                String::new()
            };
            controls = controls.child(
                row()
                    .h(28.)
                    .center()
                    .grow(1.)
                    .on_drag(State::drag)
                    .child(self.hint(id)),
            );
            if s.insertion == Insert::Access && !s.trusted {
                controls = controls.child(
                    action("Разрешить…", B::Neutral, |_, _| {
                        platform::request_access()
                    })
                    .build(k)
                    .key("authorize"),
                );
            }
            controls = controls
                .child(
                    tool("Настройки", &SETTINGS, State::toggle_settings)
                        .build(k)
                        .key("settings"),
                )
                .child(
                    action(
                        if s.committed.is_empty() {
                            "Закрыть"
                        } else {
                            "Удалить"
                        },
                        B::Ghost,
                        State::back,
                    )
                    .build(k)
                    .key("close"),
                );
        }
        let card = self
            .dictation_surface("text-surface", card)
            .w_full()
            .grow(1.)
            .min_h(0.);
        let controls = self
            .dictation_surface("controls-surface", controls)
            .size(404., geometry::CONTROLS);
        stack(s, card, controls)
    }
    fn permission(&self, s: &State) -> El {
        let message = match s.os.as_str() {
            "en" => "Включите «Молво» в System Settings → Privacy & Security → Microphone.",
            "ru" => {
                "Включите «Молво» в разделе «Системные настройки» → «Конфиденциальность и безопасность» → «Микрофон»."
            }
            _ => "Разрешите Молво использовать микрофон в настройках macOS.",
        };
        let settings = action("Открыть настройки", B::Contrast, |_, _| {
            platform::open_mic_settings()
        });
        let retry = action("Повторить", B::Neutral, State::toggle);
        self.window()
            .w_full()
            .h_full()
            .padding(S6)
            .justify_between()
            .child(self.header("Доступ к микрофону", false))
            .child(self.body(message).wrap().w_full())
            .child(
                row()
                    .gap(S2)
                    .child(settings.build(&self.k).key("mic-settings"))
                    .child(retry.build(&self.k).key("retry")),
            )
    }
}
fn stack(s: &State, card: El, controls: El) -> El {
    let root = col().w_full().h_full().gap(geometry::GAP).center_y();
    if s.config.position < 3 {
        root.child(controls).child(card)
    } else {
        root.child(card).child(controls)
    }
}
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.config.theme.scheme().is_dark(cx.env().system_dark);
    let mut k = Kit::neutral(dark);
    if !dark {
        // В светлой палитре Rune дорожка выключателя белая, как и сама карточка.
        k.c.layer_04 = k.c.layer_03;
    } else if matches!(s.page, Page::Live | Page::Result) {
        // Сохраняем контраст подсказок и предварительного текста над светлым фоном.
        k.c.text_muted = k.c.text_muted.mix(k.c.text_base, 0.12);
    }
    k.metrics.keybind = Some(rune_kit::KeybindMetrics {
        height: 22.,
        padding_x: 6.,
        radius: k.radius.md,
        label: k.ty.ui_medium,
        text_color: Some(k.c.text_base),
        ..rune_kit::KeybindMetrics::kit(&k)
    });
    let ui = Ui {
        k,
        hair: 1. / cx.env().scale,
        reduce_transparency: cx.system_reduced_transparency(),
    };
    let page = match s.page {
        Page::Hidden => return el(),
        Page::Live | Page::Result => return ui.transcript(s, cx.window_height()),
        Page::Permission => return ui.permission(s),
        Page::Settings | Page::Keys | Page::Microphones | Page::Choices => ui.settings(s),
        Page::Languages => ui.catalog(s),
        Page::Delete(id) => ui.delete(s, id),
    };
    let mut card = ui
        .window()
        .w_full()
        .grow(1.)
        .px(S6)
        .py(S3)
        .gap(S2)
        .child(page);
    if !s.idle_settings() && !s.note.is_empty() {
        card = card.child(ui.hint(&s.note).wrap().w_full());
    }
    card.h_full()
}
