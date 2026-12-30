use super::*;

// Сначала находим язык, затем объединяем пакеты: при первой установке
// «uk» должен выбрать украинский, а не первый язык общего пакета.
fn catalog_packages(query: &str, first: bool) -> Vec<&'static Language> {
    let query = query.trim().to_lowercase().replace('_', "-");
    let mut matches = Vec::new();
    for l in languages() {
        let rank = if query.is_empty() {
            u8::from(!first || l.code != "ru")
        } else {
            let name = l.name.to_lowercase();
            let code = l.code.to_lowercase().replace('_', "-");
            if code == query || name == query {
                0
            } else if name.starts_with(&query) || code.starts_with(&query) {
                1
            } else if name.contains(&query) || code.contains(&query) {
                2
            } else {
                continue;
            }
        };
        matches.push((rank, l));
    }
    matches.sort_by_key(|&(rank, _)| rank);
    let mut seen = HashSet::new();
    matches
        .into_iter()
        .map(|(_, l)| l)
        .filter(|&l| seen.insert(l.pack.as_str()))
        .collect()
}

fn package_members(l: &Language) -> impl Iterator<Item = &'static Language> {
    languages().iter().filter(move |other| other.pack == l.pack)
}

impl Ui {
    pub(super) fn catalog(&self, s: &State) -> El {
        let mut search = rune_kit::TextInput::new(&s.query)
            .label("Найти язык по названию или коду")
            .placeholder("Найти язык или код, например ru")
            .leading_icon(self.k.glyph.search)
            .large()
            .width(None)
            .on_edit(|s: &mut State| &mut s.query)
            .on_change(|_: &mut State, tx| tx.scroll_to_y("list", 0.));
        if !s.query.text.is_empty() {
            search = search
                .clear_button()
                .clear_button_label("Очистить поиск")
                .on_action(|s: &mut State, tx| {
                    s.query.replace_text_recorded("");
                    tx.scroll_to_y("list", 0.);
                    tx.focus("search", false);
                });
        }

        let first = s.packs.is_empty();
        let query = s.query.text.trim();
        let mut installed = Vec::new();
        let mut downloads = Vec::new();
        let mut items = col()
            .gap(S3)
            .key("list")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(S2);
        let packages = catalog_packages(query, first);
        // Текущая загрузка остаётся видна при смене поискового запроса.
        if let Some((pack, n)) = s.busy
            && let Some(l) = packages
                .iter()
                .copied()
                .chain(languages())
                .find(|l| l.pack == pack)
        {
            let (title, status) = if s.packs.contains(&l.pack) {
                ("Удаление пакета", self.hint("Удаление…").role("status"))
            } else {
                (
                    "Загрузка",
                    Progress::new(Some(f32::from(n) / 100.))
                        .show_value()
                        .height(4.)
                        .build(&self.k)
                        .label("Загрузка пакета")
                        .w(96.),
                )
            };
            let entry = self.package_row(l, status.key(format!("progress-{}", l.code)));
            items = items.child(self.section(title, [entry]));
        }
        if packages.is_empty() {
            items = items.child(
                self.body("Язык не найден. Проверьте название или код.")
                    .role("status")
                    .wrap()
                    .w_full(),
            );
        }
        for l in packages {
            // Показываем текущий язык первым, кроме поиска по конкретному языку.
            let l = language(s.selected())
                .filter(|active| query.is_empty() && !first && active.pack == l.pack)
                .unwrap_or(l);
            if s.busy.is_some_and(|(pack, _)| pack == l.pack) {
                continue;
            }
            if s.packs.contains(&l.pack) {
                let remove = tool(
                    &format!("Удалить пакет «{}»", l.name),
                    &TRASH,
                    move |s, tx| s.go(Page::Delete(&l.code), tx),
                )
                .variant(I::GhostDanger)
                .disabled(s.busy.is_some() || s.stop.is_some())
                .build(&self.k)
                .key(format!("remove-{}", l.code));
                installed.push(self.package_row(l, remove));
                continue;
            }
            let recommend = first && query.is_empty() && l.code == "ru";
            let download = move |s: &mut State, tx: &mut Tx| {
                s.package(l, false);
                tx.scroll_to_y("list", 0.);
            };
            let control = if first {
                let variant = if recommend { B::Contrast } else { B::Ghost };
                action("Скачать и выбрать", variant, download)
                    .disabled(s.busy.is_some())
                    .build(&self.k)
                    .label(format!("Скачать и выбрать: {}", l.name))
            } else {
                tool(&format!("Скачать пакет «{}»", l.name), &DOWNLOAD, download)
                    .disabled(s.busy.is_some())
                    .build(&self.k)
            };
            let entry = self.package_row(l, control.key(format!("download-{}", l.code)));
            if recommend {
                items = items.child(self.section("Рекомендуем", [entry]));
            } else {
                downloads.push(entry);
            }
        }
        if !installed.is_empty() {
            items = items.child(self.section("Установлено", installed));
        }
        if !downloads.is_empty() {
            items = items.child(self.section("Доступны для загрузки", downloads));
        }
        let mut page = col()
            .w_full()
            .grow(1.)
            .gap(S3)
            .child(self.header("Языки и загрузки", true))
            .child(search.build(&self.k).key("search"))
            .child(items);
        if s.note.is_empty() {
            let footer = if first {
                "Чтобы выбрать другой язык из пакета, найдите его в поиске.".to_owned()
            } else {
                format!("Загрузка не меняет выбранный язык: {}.", s.language_name())
            };
            page = page.child(self.hint(footer).wrap().w_full());
        }
        page
    }

    fn package_row(&self, l: &Language, control: El) -> El {
        let others = package_members(l)
            .filter(|other| other.code != l.code)
            .map(|other| other.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let mut entry = col()
            .w_full()
            .px(S3)
            .py(S2)
            .gap(S1)
            .key(format!("package-{}", l.pack))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(S2)
                    .child(self.body(&l.name).wrap().grow(1.).shrink().min_w(0.))
                    .child(self.hint(format!("{:.1} МиБ", l.mib).replace('.', ",")))
                    .child(control),
            );
        if !others.is_empty() {
            entry = entry.child(
                self.hint(format!("Также в пакете: {others}"))
                    .wrap()
                    .w_full(),
            );
        }
        entry
    }

    pub(super) fn delete(&self, s: &State, id: &str) -> El {
        let Some(l) = language(id) else {
            return self.catalog(s);
        };
        let names = package_members(l)
            .map(|other| other.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let warning = if s.packs.len() == 1 {
            "Это последний пакет. Для диктовки нужно будет скачать новый."
        } else {
            "Пакет можно скачать снова."
        };
        let disabled = s.busy.is_some() || s.stop.is_some() || !s.packs.contains(&l.pack);
        col()
            .w_full()
            .grow(1.)
            .gap(S3)
            .child(self.header("Удалить пакет?", true))
            .child(
                self.body("Диктовка станет недоступна для всего пакета:")
                    .wrap()
                    .w_full(),
            )
            .child(
                self.surface(col())
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .padding(S3)
                    .scroll(ScrollSpec::default())
                    .child(self.body(names).wrap().w_full()),
            )
            .child(self.hint(warning).wrap().w_full())
            .child(
                row()
                    .w_full()
                    .gap(S2)
                    .child(el().grow(1.))
                    .child(
                        action("Отмена", B::Neutral, State::back)
                            .build(&self.k)
                            .key("cancel"),
                    )
                    .child(
                        action("Удалить пакет", B::Danger, move |s, _| {
                            if s.page == Page::Delete(&l.code)
                                && s.stop.is_none()
                                && s.packs.contains(&l.pack)
                            {
                                s.package(l, true);
                            }
                        })
                        .disabled(disabled)
                        .build(&self.k)
                        .key("delete"),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_packages_preserve_the_requested_language() {
        for (q, id) in [
            ("", "ru"),
            ("UK", "uk"),
            ("Английский", "en"),
            ("украи", "uk"),
        ] {
            let results = catalog_packages(q, true);
            assert_eq!(results[0].code, id);
            assert_eq!(
                results
                    .iter()
                    .filter(|l| l.pack == "en-ru-uk.tzf.gz")
                    .count(),
                1
            );
        }
    }
}
