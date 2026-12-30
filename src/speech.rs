//! Потоковая диктовка. Только захват выполняется в обратном вызове Core Audio;
//! ресемплинг — в потоке записи, VAD и распознавание — в потоке вызывающего.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use tinyasr::{Event, Files, Models, SAMPLE_RATE, Session, Vad, VadState, Word, lid};

use crate::models;

const RATE: usize = SAMPLE_RATE as usize;
const FRAME: usize = 512; // Silero: ровно 32 мс при 16 кГц.

// Размер очереди декодера не зависит от частоты микрофона и длины его колбэка.
const BUFFER_FRAMES: usize = 15 * RATE / FRAME;
const PREROLL: usize = 32 * FRAME; // ~1 с до срабатывания VAD при выборе языка.
const OVERRUN: &str = "Распознавание не успевает за микрофоном";

pub enum Update {
    Ready,
    /// Полный подтверждённый текст и заменяемое продолжение, включая разделитель.
    Text(String, String),
    Level(f32),
    Language(String),
}

pub fn devices() -> Vec<String> {
    let mut names: Vec<_> = cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|device| device.name().ok())
        .filter(|name| !name.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}

fn mono<T: Sample>(data: &[T], channels: usize) -> Vec<f32>
where
    f32: FromSample<T>,
{
    data.chunks_exact(channels)
        .map(|frame| {
            let x = frame.iter().copied().map(f32::from_sample).sum::<f32>() / channels as f32;
            if x.is_finite() { x.clamp(-1., 1.) } else { 0. }
        })
        .collect()
}

struct Microphone(cpal::Stream);

impl Drop for Microphone {
    fn drop(&mut self) {
        // Для выбранного устройства Core Audio может удерживать ещё одну ссылку
        // на поток в обработчике отключения. Не полагаемся только на drop.
        let _ = self.0.pause();
    }
}

struct Capture<S = Microphone> {
    stream: Option<S>,
    audio: Receiver<Vec<f32>>,
    errors: Receiver<String>,
    stop: Receiver<bool>,
    converter: Converter,
    ready: VecDeque<f32>,
}

fn capture<T: SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    stop: Receiver<bool>,
) -> Result<Capture>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let rate = config.sample_rate.0;
    ensure!(
        channels > 0 && lid::RATES.contains(&rate),
        "Неверный формат микрофона"
    );
    // До ресемплера не более 128 блоков по 2048 моносемплов (1 МиБ).
    let (tx, audio) = mpsc::sync_channel(128);
    let (err, errors) = mpsc::sync_channel(1);
    let overflow = err.clone();
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                for block in data.chunks(2048 * channels) {
                    match tx.try_send(mono(block, channels)) {
                        Ok(()) => {}
                        Err(TrySendError::Disconnected(_)) => break,
                        Err(TrySendError::Full(_)) => {
                            let _ = overflow.try_send(OVERRUN.into());
                            break;
                        }
                    }
                }
            },
            move |e| {
                let _ = err.try_send(e.to_string());
            },
            None,
        )
        .context("Не удалось открыть микрофон")?;
    let stream = Microphone(stream);
    stream.0.play().context("Не удалось начать запись")?;
    Ok(Capture {
        stream: Some(stream),
        audio,
        errors,
        stop,
        converter: Converter::new(rate),
        ready: VecDeque::new(),
    })
}

// Ресемплер tinyasr работает с целым отрезком. Стыки делаем с перекрытием
// шире ядра фильтра и только на границах целых периодов обеих частот.
struct Converter {
    rate: u32,
    block: usize,
    margin: usize,
    left: usize,
    pending: Vec<f32>,
}

impl Converter {
    fn new(rate: u32) -> Self {
        let (mut a, mut b) = (rate as usize, RATE);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let period = rate as usize / a;
        let align = |n: usize| n.next_multiple_of(period);
        Self {
            rate,
            block: align(rate as usize / 25),
            margin: align((rate as usize / 500).max(16)),
            left: 0,
            pending: Vec::new(),
        }
    }

    fn push(&mut self, pcm: &[f32], end: bool, out: &mut VecDeque<f32>) {
        if self.rate == SAMPLE_RATE {
            out.extend(pcm);
            return;
        }
        self.pending.extend_from_slice(pcm);
        while self.pending.len() >= self.left + self.block + self.margin
            || (end && self.pending.len() > self.left)
        {
            let n = self.block.min(self.pending.len() - self.left);
            let limit = (self.left + n + self.margin).min(self.pending.len());
            let converted = lid::resample(&self.pending[..limit], self.rate, SAMPLE_RATE);
            let scale = |len: usize| len * RATE / self.rate as usize;
            out.extend(
                converted[scale(self.left)..scale(self.left + n)]
                    .iter()
                    .map(|x| x.clamp(-1., 1.)),
            );
            let keep = self.margin.min(n);
            self.pending.drain(..self.left + n - keep);
            self.left = keep;
        }
    }
}

enum Packet {
    Audio(Vec<f32>),
    End,
    Cancel,
}

impl<S> Capture<S> {
    fn next(&mut self, finished: &Receiver<()>) -> Result<Packet> {
        loop {
            if !matches!(finished.try_recv(), Err(TryRecvError::Empty)) {
                return Ok(Packet::End);
            }
            if self.stream.is_some() {
                match self.stop.try_recv() {
                    Ok(false) | Err(TryRecvError::Disconnected) => return Ok(Packet::Cancel),
                    Ok(true) => {
                        // Не принимать новый звук во время финального прохода, но сохранить
                        // всё, что уже попало в очередь до команды остановки.
                        self.stream.take();
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if let Ok(error) = self.errors.try_recv() {
                bail!("Ошибка записи: {error}");
            }
            if self.stream.is_none() && self.ready.len() < FRAME {
                if let Ok(block) = self.audio.try_recv() {
                    self.converter.push(&block, false, &mut self.ready);
                    continue;
                }
                self.converter.push(&[], true, &mut self.ready);
            }
            if self.ready.len() >= FRAME || self.stream.is_none() {
                let n = FRAME.min(self.ready.len());
                return Ok(if n == 0 {
                    Packet::End
                } else {
                    Packet::Audio(self.ready.drain(..n).collect())
                });
            }
            match self.audio.recv_timeout(Duration::from_millis(5)) {
                Ok(block) => self.converter.push(&block, false, &mut self.ready),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => bail!("Микрофон отключён"),
            }
        }
    }

    fn record(mut self, tx: &SyncSender<Vec<f32>>, finished: &Receiver<()>) -> Result<bool> {
        loop {
            match self.next(finished)? {
                Packet::Cancel => return Ok(false),
                Packet::End => return Ok(true),
                Packet::Audio(block) => match tx.try_send(block) {
                    Ok(()) => {}
                    Err(TrySendError::Disconnected(_)) => return Ok(true),
                    Err(TrySendError::Full(_)) => bail!("{OVERRUN}"),
                },
            }
        }
    }
}

fn open(mic: &str, stop: Receiver<bool>) -> Result<Option<Capture>> {
    if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        return Ok(None);
    }
    let host = cpal::default_host();
    let device = if mic.is_empty() {
        host.default_input_device()
            .context("Нет системного микрофона")?
    } else {
        host.input_devices()?
            .find(|d| d.name().is_ok_and(|n| n == mic))
            .with_context(|| format!("Не найден микрофон «{mic}»"))?
    };
    let config = device
        .default_input_config()
        .context("Не удалось узнать формат микрофона")?;
    // Перечисление устройств может затянуться. Не начинаем запись после отмены.
    if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        return Ok(None);
    }
    let source = match config.sample_format() {
        SampleFormat::F32 => capture::<f32>(&device, &config.config(), stop)?,
        SampleFormat::I16 => capture::<i16>(&device, &config.config(), stop)?,
        SampleFormat::U16 => capture::<u16>(&device, &config.config(), stop)?,
        format => bail!("Неподдерживаемый формат микрофона: {format}"),
    };
    Ok(Some(source))
}

/// `stop`: true — обработать хвост; false или закрытие канала — отменить.
pub fn run(
    lang: &str,
    mic: &str,
    stop: Receiver<bool>,
    mut emit: impl FnMut(Update),
) -> Result<String> {
    // Поток CPAL остаётся в потоке записи. Stop не ждёт распаковки модели,
    // определения языка или очередного прохода распознавания.
    let aborted = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (tx, audio) = mpsc::sync_channel(BUFFER_FRAMES);
        let (active, finished) = mpsc::channel();
        let aborted = &aborted;
        let worker = scope.spawn(move || {
            let result = open(mic, stop).and_then(|source| match source {
                Some(source) => source.record(&tx, &finished),
                None => Ok(false),
            });
            // До закрытия tx: отмена и ошибки имеют приоритет над накопленным звуком.
            aborted.store(!matches!(result, Ok(true)), Ordering::Release);
            result
        });
        // Готовность означает реальный звук, а не окончание загрузки модели.
        // peek оставляет первый блок для обычной обработки, в том числе после Stop.
        let mut blocks = audio.into_iter().peekable();
        let decoded = if blocks.peek().is_some() && !aborted.load(Ordering::Acquire) {
            emit(Update::Ready);
            recognize(
                lang,
                move || {
                    // drop(next) закрывает active и останавливает даже молчащий микрофон.
                    let _active = &active;
                    let block = blocks.next();
                    Ok(if aborted.load(Ordering::Acquire) {
                        Packet::Cancel
                    } else {
                        block.map_or(Packet::End, Packet::Audio)
                    })
                },
                |update| {
                    if !aborted.load(Ordering::Acquire) {
                        emit(update);
                    }
                },
            )
        } else {
            Ok(String::new())
        };
        if worker
            .join()
            .map_err(|_| anyhow::anyhow!("Сбой потока записи"))??
        {
            decoded
        } else {
            Ok(String::new())
        }
    })
}

/// Тот же потоковый декодер для готового моносигнала 16 кГц.
pub fn transcribe(lang: &str, pcm: &[f32]) -> Result<String> {
    let mut blocks = pcm.chunks(FRAME);
    recognize(
        lang,
        move || {
            Ok(match blocks.next() {
                Some(block) => Packet::Audio(block.to_vec()),
                None => Packet::End,
            })
        },
        |_| {},
    )
}

#[derive(Default)]
struct Activity {
    voiced: bool,
    speech: usize,
    quiet: usize,
}

impl Activity {
    fn update(&mut self, probability: f32) {
        self.voiced = probability > if self.voiced { 0.35 } else { 0.5 };
        if self.voiced {
            self.speech += FRAME;
            self.quiet = 0;
        } else if self.speech < 3 * FRAME {
            self.speech = 0; // Щелчка недостаточно для выбора языка.
        } else {
            self.quiet += FRAME;
        }
    }
}

// Silero может пропустить первые тихие слоги. Пока речь не подтверждена,
// сохраняем скользящее окно; с первого срабатывания — и окно, и всю фразу.
fn remember(prefix: &mut VecDeque<f32>, block: &[f32], speech: bool) {
    prefix.extend(block);
    if !speech && prefix.len() > PREROLL {
        prefix.drain(..prefix.len() - PREROLL);
    }
}

// У каталога фиксированные SHA-256. Кэшируем только один проверенный пакет,
// без сессии, текста или звука. Установку проверяем и при каждом новом сеансе.
struct ReadyModel {
    pack: &'static str,
    model: Arc<Models>,
}
static MODEL: Mutex<Option<ReadyModel>> = Mutex::new(None);
fn load_model(pack: &'static str) -> Result<Arc<Models>> {
    let mut cached = MODEL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prev) = cached.as_ref()
        && prev.pack == pack
    {
        return Ok(Arc::clone(&prev.model));
    }
    *cached = None;
    let mut model = Models::load(Files {
        asr: &models::bytes(pack)?,
        vad: &models::bytes("silero_vad.onnx.gz")?,
    })
    .map_err(anyhow::Error::msg)?;
    model.set_threads(4);
    let model = Arc::new(model);
    *cached = Some(ReadyModel {
        pack,
        model: Arc::clone(&model),
    });
    Ok(model)
}

/// Только распаковка модели в фоне. Устройство записи здесь не открывается.
pub fn prepare(lang: &str) {
    let lang = lang.to_owned();
    std::thread::spawn(move || {
        let mut packs = models::languages()
            .iter()
            .filter(|l| (lang == "auto" || lang == l.code) && models::installed(&l.pack))
            .map(|l| l.pack.as_str());
        if let Some(pack) = packs.next()
            && packs.all(|p| p == pack)
        {
            // Ошибку загрузки покажет запуск диктовки, если проблема сохранится.
            let _ = load_model(pack);
        } else {
            let mut cached = MODEL.lock().unwrap_or_else(|e| e.into_inner());
            if cached.as_ref().is_some_and(|c| !models::installed(c.pack)) {
                *cached = None;
            }
        }
    });
}

fn recognize(
    lang: &str,
    next: impl FnMut() -> Result<Packet>,
    mut emit: impl FnMut(Update),
) -> Result<String> {
    let choices: Vec<_> = models::languages()
        .iter()
        .filter(|l| (lang == "auto" || lang == l.code) && models::installed(&l.pack))
        .collect();
    ensure!(
        !choices.is_empty(),
        "Сначала установите модель для выбранного языка"
    );
    let mut prefix = VecDeque::new();
    let mut input = Some(next);

    // Session заимствует одну модель до конца диктовки. При автоопределении
    // сначала слушаем начало фразы, затем проигрываем его выбранной модели.
    let selected = if let [only] = choices.as_slice() {
        *only
    } else {
        let vad =
            Vad::from_onnx(&models::bytes("silero_vad.onnx.gz")?).map_err(anyhow::Error::msg)?;
        let mut state = VadState::new();
        let mut activity = Activity::default();
        let detector = lid::Model::from_bytes(&models::bytes("tinylid.bin.gz")?)
            .map_err(anyhow::Error::msg)?;
        let candidates: Vec<_> = choices.iter().map(|l| l.code.as_str()).collect();
        while let Some(next) = input.as_mut() {
            match next()? {
                Packet::Cancel => return Ok(String::new()),
                Packet::End => {
                    input = None;
                    break;
                }
                Packet::Audio(block) => {
                    emit(level(&block));
                    if block.len() == FRAME {
                        activity.update(vad.chunk(&mut state, &block));
                    }
                    remember(&mut prefix, &block, activity.speech > 0);
                    if activity.speech >= RATE * 3 / 2
                        || activity.quiet >= RATE / 2
                        || prefix.len() >= RATE * 4
                    {
                        break;
                    }
                }
            }
        }
        if activity.speech == 0 {
            return Ok(String::new());
        }
        let (code, _) = detector
            .detect(prefix.make_contiguous(), &candidates)
            .context("Не удалось определить язык речи")?;
        choices
            .iter()
            .copied()
            .find(|l| l.code == code)
            .with_context(|| format!("Нет модели для языка {code}"))?
    };
    emit(Update::Language(selected.code.clone()));
    let model = load_model(&selected.pack)?;
    let mut session =
        Session::new(&model, &selected.code, Default::default()).map_err(anyhow::Error::msg)?;
    let mut text = String::new();
    for chunk in prefix.make_contiguous().chunks(FRAME) {
        report(&mut text, session.push(chunk), &mut emit);
    }
    if let Some(next) = input
        && !feed_stream(next, |block| session.push(block), &mut text, &mut emit)?
    {
        return Ok(String::new());
    }
    report(&mut text, session.finish(), &mut emit);
    Ok(text)
}

// Конец фразы у модели не завершает диктовку. Только End разрешает финализацию.
fn feed_stream(
    mut next: impl FnMut() -> Result<Packet>,
    mut push: impl FnMut(&[f32]) -> Vec<Event>,
    text: &mut String,
    emit: &mut impl FnMut(Update),
) -> Result<bool> {
    loop {
        match next()? {
            Packet::Cancel => return Ok(false),
            Packet::End => return Ok(true),
            Packet::Audio(block) => {
                emit(level(&block));
                report(text, push(&block), emit);
            }
        }
    }
}

fn level(block: &[f32]) -> Update {
    let rms = (block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32).sqrt();
    Update::Level((rms * 8.).min(1.))
}

fn append(out: &mut String, words: impl IntoIterator<Item = Word>, preceding: bool) {
    for word in words {
        if !word.join && (preceding || !out.is_empty()) {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
}

fn report(text: &mut String, events: Vec<Event>, emit: &mut impl FnMut(Update)) {
    let mut partial = String::new();
    let mut changed = false;
    for event in events {
        match event {
            Event::Commit(words) => {
                append(text, words, false);
                partial.clear();
            }
            Event::Replace(words) => {
                text.clear();
                append(text, words, false);
                partial.clear();
            }
            Event::Partial { open, tail } => {
                partial.clear();
                append(&mut partial, open.into_iter().chain(tail), !text.is_empty());
            }
            Event::Eou { .. } => continue,
        }
        changed = true;
    }
    if changed {
        emit(Update::Text(text.clone(), partial));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_to_mono() {
        assert_eq!(mono(&[0i16, 16384, i16::MIN, 0], 2), [0.25, -0.5]);
        assert_eq!(mono(&[f32::NAN, 2., -2.], 1), [0., 1., -1.]);
    }

    #[test]
    fn fragmented_capture_matches_whole_signal_including_tail() {
        let signal: Vec<_> = (0..15_871)
            .map(|i| (i as f32 * 0.173).sin() * 0.5)
            .collect();
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000] {
            let mut converter = Converter::new(rate);
            let mut out = VecDeque::new();
            for data in signal.chunks(173) {
                converter.push(data, false, &mut out);
            }
            assert!(!out.is_empty());
            converter.push(&[], true, &mut out);
            let expected = lid::resample(&signal, rate, SAMPLE_RATE);
            assert_eq!(out.len(), expected.len(), "{rate}");
            assert!(
                out.iter().zip(expected).all(|(x, y)| (x - y).abs() < 1e-5),
                "{rate}"
            );
        }
    }

    fn synthetic(rate: u32, samples: &[f32], stop: Receiver<bool>) -> Capture<()> {
        let (tx, audio) = mpsc::channel();
        for block in samples.chunks(173) {
            tx.send(block.to_vec()).unwrap();
        }
        Capture {
            stream: Some(()),
            audio,
            errors: mpsc::channel().1,
            stop,
            converter: Converter::new(rate),
            ready: VecDeque::new(),
        }
    }

    #[test]
    fn stop_while_decoder_is_loading_preserves_first_sample_and_tail() {
        for length in [0, 257, 16_381] {
            let mut samples = vec![0.; length];
            if length > 0 {
                samples[0] = 1.;
                samples[length - 1] = -0.8;
            }
            for rate in [SAMPLE_RATE, 48_000] {
                let (stop, rx) = mpsc::channel();
                let capture = synthetic(rate, &samples, rx);
                let (tx, frames) = mpsc::sync_channel(BUFFER_FRAMES);
                let (_active, finished) = mpsc::channel();
                stop.send(true).unwrap();
                drop(stop);
                // Декодер ещё не читает очередь. Микрофон должен уже остановиться.
                assert!(capture.record(&tx, &finished).unwrap());
                drop(tx);
                let actual: Vec<_> = frames.into_iter().flatten().collect();
                let expected = lid::resample(&samples, rate, SAMPLE_RATE);
                assert_eq!(actual, expected, "{length} samples at {rate} Hz");
            }
        }
    }

    #[test]
    fn cancel_and_disconnect_discard_pending_audio() {
        for cancel in [true, false] {
            let (stop, rx) = mpsc::channel();
            let capture = synthetic(SAMPLE_RATE, &[1.; FRAME], rx);
            let (tx, frames) = mpsc::sync_channel(1);
            let (_active, finished) = mpsc::channel();
            if cancel {
                stop.send(false).unwrap();
            }
            drop(stop);
            assert!(!capture.record(&tx, &finished).unwrap());
            assert!(frames.try_recv().is_err());
        }
    }

    #[test]
    fn overflow_or_microphone_error_must_not_return_truncated_success() {
        let (_active, finished) = mpsc::channel();
        let (tx, _frames) = mpsc::sync_channel(1);
        let (stop, rx) = mpsc::channel();
        let capture = synthetic(SAMPLE_RATE, &[0.; FRAME * 2], rx);
        stop.send(true).unwrap();
        let err = capture.record(&tx, &finished).unwrap_err();
        assert_eq!(err.to_string(), OVERRUN);

        let (stop, rx) = mpsc::channel();
        let mut capture = synthetic(SAMPLE_RATE, &[0.; FRAME], rx);
        let (err, errors) = mpsc::channel();
        capture.errors = errors;
        err.send("test".to_owned()).unwrap();
        stop.send(true).unwrap();
        let err = capture.record(&tx, &finished).unwrap_err();
        assert_eq!(err.to_string(), "Ошибка записи: test");
    }

    #[test]
    fn delayed_vad_keeps_quiet_onset_and_bounds_leading_silence() {
        for silence in [0, 200] {
            let mut prefix = VecDeque::new();
            for _ in 0..silence {
                remember(&mut prefix, &[0.; FRAME], false);
            }
            // Первые 640 мс VAD не заметил. После срабатывания окно уже не сдвигается.
            for _ in 0..20 {
                remember(&mut prefix, &[0.05; FRAME], false);
            }
            assert!(prefix.len() <= PREROLL);
            for _ in 0..40 {
                remember(&mut prefix, &[0.5; FRAME], true);
            }
            let samples = prefix.make_contiguous();
            let onset = samples.len() - 60 * FRAME;
            assert_eq!(onset, (silence * FRAME).min(PREROLL - 20 * FRAME));
            assert!(samples[..onset].iter().all(|&x| x == 0.));
            assert!(
                samples[onset..onset + 20 * FRAME]
                    .iter()
                    .all(|&x| x == 0.05)
            );
            assert!(samples[onset + 20 * FRAME..].iter().all(|&x| x == 0.5));
        }
    }

    #[test]
    fn language_detection_ignores_clicks_and_counts_quiet_after_speech() {
        let mut activity = Activity::default();
        activity.update(0.9);
        for _ in 0..60 {
            activity.update(0.);
        }
        assert_eq!((activity.speech, activity.quiet), (0, 0));
        for p in [0.9, 0.4, 0.4, 0.] {
            activity.update(p);
        }
        assert_eq!((activity.speech, activity.quiet), (3 * FRAME, FRAME));
        activity.update(0.9);
        assert_eq!((activity.speech, activity.quiet), (4 * FRAME, 0));
    }

    #[test]
    fn speech_after_long_silence_reaches_the_same_stream_until_stop() {
        // Две синтетические фразы, между ними 32 секунды тишины.
        let mut blocks = std::iter::repeat_n(0.5, 16)
            .chain(std::iter::repeat_n(0., 32 * RATE / FRAME))
            .chain(std::iter::repeat_n(0.75, 16));
        let mut stopped = false;
        let next = || {
            Ok(match blocks.next() {
                Some(x) => Packet::Audio(vec![x; FRAME]),
                None => {
                    stopped = true;
                    Packet::End
                }
            })
        };
        let mut previous = 0.;
        let push = |block: &[f32]| {
            let x = block[0];
            if std::mem::replace(&mut previous, x) == x {
                return vec![];
            }
            if x == 0. {
                return vec![Event::Eou { at: 0.512, p: 1. }];
            }
            vec![Event::Commit(vec![Word {
                text: if x == 0.5 { "До" } else { "после" }.into(),
                start: 0.,
                end: 0.,
                join: false,
            }])]
        };
        let mut text = String::new();
        assert!(feed_stream(next, push, &mut text, &mut |_| {}).unwrap());
        assert!(stopped);
        assert_eq!(text, "До после");
    }

    #[test]
    fn partial_is_replaced_and_never_committed_twice() {
        let word = |s: &str, join| Word {
            text: s.into(),
            start: 0.,
            end: 0.,
            join,
        };
        let mut text = String::new();
        let mut changes = vec![];
        let mut emit = |u| {
            if let Update::Text(a, b) = u {
                changes.push((a, b));
            }
        };
        report(
            &mut text,
            vec![
                Event::Commit(vec![word("Текст:", false)]),
                Event::Partial {
                    open: vec![word("你", false)],
                    tail: vec![word("好", true)],
                },
            ],
            &mut emit,
        );
        report(
            &mut text,
            vec![Event::Commit(vec![word("你好!", false)])],
            &mut emit,
        );
        report(
            &mut text,
            vec![Event::Replace(vec![word("Готово.", false)])],
            &mut emit,
        );
        assert_eq!(
            changes,
            [
                ("Текст:".into(), " 你好".into()),
                ("Текст: 你好!".into(), String::new()),
                ("Готово.".into(), String::new())
            ]
        );
        assert_eq!(text, "Готово.");
    }
}
