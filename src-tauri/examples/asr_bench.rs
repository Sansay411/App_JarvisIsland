//! TinyASR against GigaAM on the same synthetic Russian commands: word error
//! rate and decode time. No microphone, no network, no user data.
//! cargo run --release --example asr_bench -- [model.tzf]
use std::path::PathBuf;
use std::time::Instant;

use jarvis_lib::voice::{
    audio::Resampler, conditioner, models, neural::NeuralVoice, stt::Recognizer,
};

const PHRASES: &[&str] = &[
    "Джарвис, какая сегодня погода?",
    "Джарвис, поставь таймер на пять минут.",
    "Открой браузер и найди рецепт блинов.",
    "Джарвис, включи музыку погромче.",
    "Напомни мне позвонить маме в семь вечера.",
    "Сколько времени?",
    "Стоп.",
    "Дальше.",
    "Громче.",
    "Поставь на паузу.",
    "Следующий трек.",
    "Сделай громкость тридцать процентов.",
    "Закрой это окно и открой калькулятор.",
    "Джарвис, что у меня сегодня в календаре?",
    "Сделай скриншот и объясни, что на экране.",
    "Напиши Артёму, что я опоздаю на десять минут.",
    "Выключи свет в спальне и включи на кухне.",
    "Открой папку загрузки и найди последний договор.",
    "Переведи выделенный текст на английский язык.",
    "Создай новую заметку: купить молоко, хлеб и яйца.",
    "Джарвис, прокрути страницу вниз и нажми кнопку войти.",
    "Какой курс доллара к тенге сегодня?",
    "Запусти сборку проекта и покажи ошибки.",
    "Спасибо, пока всё.",
    "Тише.",
    "Пауза.",
    "Хватит.",
    "Да.",
    "Нет.",
    "Отмена.",
    "Джарвис.",
    "Назад.",
];

fn words(t: &str) -> Vec<String> {
    t.to_lowercase()
        .replace('ё', "е")
        .replace('%', " процентов")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "5" => "пять".into(),
            "7" => "семь".into(),
            "10" => "десять".into(),
            "30" => "тридцать".into(),
            w => w.to_string(),
        })
        .collect()
}

fn errors(want: &[String], got: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=got.len()).collect();
    for (i, w) in want.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, g) in got.iter().enumerate() {
            let sub = diag + usize::from(w != g);
            diag = row[j + 1];
            row[j + 1] = sub.min(row[j] + 1).min(diag + 1);
        }
    }
    row[got.len()]
}

fn to_16k(rate: u32, x: &[f32]) -> Vec<f32> {
    let mut out = Vec::new();
    Resampler::new(rate, 16_000).process(x, &mut out);
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    // Without an argument, the downloaded TinyASR.
    let tiny = args.next().map_or_else(
        || models::asset(models::TINY).expect("catalog").path(),
        PathBuf::from,
    );
    let engines = [
        ("TinyASR", Recognizer::load(&tiny).expect("TinyASR")),
        (
            "GigaAM ",
            Recognizer::load(&models::asset(models::PRECISE).expect("catalog").path())
                .expect("GigaAM"),
        ),
    ];
    let mut set = Vec::new();
    for id in ["supertonic-3:6", "supertonic-3:1"] {
        let voice = NeuralVoice::load(id, 1.0).expect("Supertonic");
        for phrase in PHRASES {
            let (rate, pcm) = voice.synthesize(phrase).unwrap();
            // As the detector cuts it: little before the first sound.
            let mut x = vec![0.0; 1_600];
            x.extend(to_16k(rate, &pcm));
            x.extend([0.0; 4_800]);
            set.push((*phrase, conditioner::peak_normalize(&x)));
        }
    }
    for (label, noise) in [("quiet", 0.0f32), ("SNR 6 dB", 0.14)] {
        for (name, engine) in &engines {
            let (mut wrong, mut total, mut exact, mut ms) = (0, 0, 0, 0.0);
            let mut seed = 7u32;
            for (phrase, x) in &set {
                let mut lp = 0.0f32;
                let y: Vec<f32> = x
                    .iter()
                    .map(|s| {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        lp = 0.6 * lp + 0.4 * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0);
                        s + lp * noise
                    })
                    .collect();
                let t = Instant::now();
                let text = engine.transcribe(&y).unwrap().text;
                ms += t.elapsed().as_secs_f64() * 1000.0;
                let want = words(phrase);
                let e = errors(&want, &words(&text));
                wrong += e;
                total += want.len();
                exact += usize::from(e == 0);
                if e > 0 && noise == 0.0 {
                    println!("  {name} {phrase} -> {text}");
                }
            }
            println!(
                "{label:>8} | {name} | WER {:>5.1}% | exact {exact}/{} | {:.0} ms per phrase",
                wrong as f32 * 100.0 / total as f32,
                set.len(),
                ms / set.len() as f64
            );
        }
    }
}
