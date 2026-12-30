//! Локальный каталог TinyASR. Обновление метаданных: `python3 update_catalog.py`.
//! Один ASR-пакет может обслуживать несколько языков; удаляется он целиком.

use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{LazyLock, Mutex},
};

const COMMON: [&str; 2] = ["silero_vad.onnx.gz", "tinylid.bin.gz"];

#[derive(Clone, Debug, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
    pub pack: String,
    /// Размер сжатого ASR-пакета без общих VAD и LID.
    #[serde(skip)]
    pub mib: f32,
}

#[derive(Deserialize)]
struct Pack {
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Catalog {
    revision: String,
    packs: HashMap<String, Pack>,
    languages: Vec<Language>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut catalog: Catalog = serde_json::from_str(include_str!("catalog.json"))
        .expect("Некорректный встроенный каталог TinyASR");
    for lang in &mut catalog.languages {
        lang.mib = catalog.packs[&lang.pack].size as f32 / 1_048_576.0;
    }
    catalog
});

pub fn languages() -> &'static [Language] {
    &CATALOG.languages
}

fn directory() -> Result<PathBuf> {
    let home = std::env::home_dir().context("Нет домашнего каталога")?;
    Ok(home.join("Library/Application Support/Molvi/models"))
}

fn lookup(name: &str) -> Result<&'static Pack> {
    CATALOG.packs.get(name).context("Неизвестный пакет TinyASR")
}

fn asr(name: &str) -> Result<()> {
    lookup(name)?;
    ensure!(name.ends_with(".tzf.gz"), "Выберите языковой пакет TinyASR");
    Ok(())
}

impl Pack {
    fn check(&self, data: &[u8]) -> Result<()> {
        ensure!(data.len() as u64 == self.size, "Неверный размер файла");
        ensure!(
            format!("{:x}", Sha256::digest(data)) == self.sha256,
            "Не совпала контрольная сумма SHA-256"
        );
        Ok(())
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(
            meta.is_file() && meta.len() == self.size,
            "Повреждённый файл модели"
        );
        let mut data = Vec::with_capacity(self.size as usize);
        File::open(path)?
            .take(self.size + 1)
            .read_to_end(&mut data)?;
        self.check(&data)?;
        Ok(data)
    }
}

// Список языков может запрашивать статус одного файла много раз за кадр.
// Изменение содержимого или подмена файла сбрасывают попадание в кэш.
#[derive(PartialEq)]
struct Stamp(u64, u64, i64, i64);

fn valid(dir: &Path, name: &str) -> bool {
    static CACHE: LazyLock<Mutex<HashMap<PathBuf, (Stamp, bool)>>> = LazyLock::new(Mutex::default);
    let Ok(pack) = lookup(name) else { return false };
    let path = dir.join(name);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != pack.size {
        return false;
    }
    let stamp = Stamp(meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((old, ok)) = cache.get(&path)
        && *old == stamp
    {
        return *ok;
    }
    let ok = pack.read(&path).is_ok();
    cache.insert(path, (stamp, ok));
    ok
}

/// Языковой пакет готов только вместе с обеими служебными моделями.
pub fn installed(pack: &str) -> bool {
    directory().is_ok_and(|dir| {
        valid(&dir, pack) && (COMMON.contains(&pack) || COMMON.iter().all(|name| valid(&dir, name)))
    })
}

/// Для декодера проверяем сами прочитанные байты, независимо от кэша статуса.
pub fn bytes(pack: &str) -> Result<Vec<u8>> {
    let data = lookup(pack)?
        .read(&directory()?.join(pack))
        .with_context(|| format!("Не удалось прочитать {pack}"))?;
    let mut model = Vec::new();
    GzDecoder::new(&data[..])
        .read_to_end(&mut model)
        .with_context(|| format!("Не удалось распаковать {pack}"))?;
    Ok(model)
}

fn download(name: &str, mut received: impl FnMut(u64)) -> Result<Vec<u8>> {
    let pack = lookup(name)?;
    let url = format!(
        "https://huggingface.co/TelegramMessenger/TinyASR/resolve/{}/models/{name}",
        CATALOG.revision
    );
    // -q первым аргументом: локальный .curlrc не должен менять поток данных или место записи.
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--connect-timeout",
            "20",
            "--speed-limit",
            "1024",
            "--speed-time",
            "45",
            "--max-time",
            "900",
            "--max-filesize",
        ])
        .arg(pack.size.to_string())
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .context("Не удалось запустить curl")?;
    let mut stream = child.stdout.take().expect("stdout piped");
    let mut data = Vec::with_capacity(pack.size as usize);
    let result = (|| -> Result<()> {
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = stream.read(&mut buf)?;
            if n == 0 {
                break;
            }
            ensure!(
                data.len() + n <= pack.size as usize,
                "Файл больше ожидаемого"
            );
            data.extend_from_slice(&buf[..n]);
            received(n as u64);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    ensure!(status.success(), "Ошибка загрузки curl ({status})");
    pack.check(&data)?;
    Ok(data)
}

// Параллельные установки и удаление не должны конкурировать за общие модели.
fn lock(dir: &Path) -> Result<File> {
    let file = File::open(dir)?;
    file.try_lock().context("Хранилище моделей занято")?;
    Ok(file)
}

fn publish(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let temp = dir.join(format!(".{name}.{}.part", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(result?)
}

/// Прогресс по байтам недостающих файлов. 100 означает, что все файлы опубликованы.
pub fn install(pack: &str, mut progress: impl FnMut(u8)) -> Result<()> {
    asr(pack)?;
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let _lock = lock(&dir)?;
    progress(0);
    let missing: Vec<_> = COMMON
        .into_iter()
        .chain([pack])
        .filter(|name| !valid(&dir, name))
        .collect();
    let total: u64 = missing.iter().map(|name| CATALOG.packs[*name].size).sum();
    let mut loaded = 0;
    let mut last = 0;
    // Проверяем весь комплект до изменения файлов. ASR публикуем последним.
    let mut pending = Vec::new();
    for name in missing {
        let data = download(name, |n| {
            loaded += n;
            let percent = (loaded * 99 / total) as u8;
            if percent > last {
                last = percent;
                progress(percent);
            }
        })
        .with_context(|| format!("Не удалось загрузить {name}"))?;
        pending.push((name, data));
    }
    for (name, data) in pending {
        publish(&dir, name, &data).with_context(|| format!("Не удалось сохранить {name}"))?;
    }
    progress(100);
    Ok(())
}

fn unlink(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => Ok(other?),
    }
}

/// Удаляет пакет для всех его языков. VAD и LID остаются до последнего ASR.
pub fn remove(pack: &str) -> Result<()> {
    asr(pack)?;
    let dir = directory()?;
    if !dir.try_exists()? {
        return Ok(());
    }
    let _lock = lock(&dir)?;
    unlink(&dir.join(pack))?;
    for entry in fs::read_dir(&dir)? {
        if entry?.file_name().as_encoded_bytes().ends_with(b".tzf.gz") {
            return Ok(());
        }
    }
    for name in COMMON {
        unlink(&dir.join(name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_unique_codes_and_shared_pack() {
        let mut codes = HashSet::new();
        for lang in languages() {
            assert!(codes.insert(lang.code.as_str()));
            assert!(asr(&lang.pack).is_ok() && lang.mib > 0.0);
            assert!(!lang.name.is_empty());
        }
        for code in ["en", "ru", "uk"] {
            let lang = languages().iter().find(|lang| lang.code == code).unwrap();
            assert_eq!(lang.pack, "en-ru-uk.tzf.gz");
        }
        assert!(codes.contains("zh-Hant") && codes.contains("zh-Hans"));
    }

    #[test]
    fn only_known_asr_packages_can_be_modified() {
        for name in COMMON {
            assert!(lookup(name).is_ok());
            assert!(asr(name).is_err());
        }
        for name in ["../en-ru-uk.tzf.gz", "/tmp/ru.tzf.gz", "unknown.tzf.gz"] {
            assert!(lookup(name).is_err());
        }
    }

    #[test]
    fn rejects_corruption_even_with_correct_size() {
        let pack = Pack {
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        assert!(pack.check(b"abc").is_ok());
        assert!(pack.check(b"abd").is_err());
        assert!(pack.check(b"ab").is_err());
    }
}
