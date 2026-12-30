//! Speech models for the local voice, downloaded on demand and checked against
//! a pinned size and SHA-256: TinyASR from its repository (one gzipped file at
//! a fixed commit), Pokka from Hugging Face (separate files at a fixed
//! revision), GigaAM, Silero VAD and Supertonic from the sherpa-onnx
//! releases on GitHub. Archives are unpacked into the models folder.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Stt,
    Vad,
    Tts,
}

pub struct Asset {
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    /// Release file name.
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// Where the file is, up to its name.
    pub base: &'static str,
    /// Size after unpacking, for a single gzipped file; 0 otherwise.
    pub unpacked: u64,
    /// A folder of separate files, each checked by itself; `file` is the
    /// folder then and `sha256` is empty.
    pub parts: &'static [Part],
}

pub struct Part {
    /// Path inside the folder.
    pub path: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

impl Asset {
    /// Archives unpack into a folder named after the archive.
    pub fn is_archive(&self) -> bool {
        self.file.ends_with(".tar.bz2")
    }

    fn is_gzip(&self) -> bool {
        self.file.ends_with(".gz")
    }

    /// The model file, or the unpacked folder for archives.
    pub fn path(&self) -> PathBuf {
        models_dir().join(
            self.file
                .trim_end_matches(".tar.bz2")
                .trim_end_matches(".gz"),
        )
    }

    pub fn installed(&self) -> bool {
        let p = self.path();
        if self.is_archive() || !self.parts.is_empty() {
            p.join(".complete").is_file()
        } else {
            let want = if self.is_gzip() {
                self.unpacked
            } else {
                self.size
            };
            std::fs::metadata(&p)
                .map(|m| m.len() == want)
                .unwrap_or(false)
        }
    }
}

const ASR_RELEASE: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/";
const TTS_RELEASE: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/";
const TINYASR: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/39021c5372df3d311c9968583c60331e03ab097b/models/";

const POKKA: &str =
    "https://huggingface.co/bgub/pokka/resolve/1d01f1defb43f71f35869675f0dd00be3a366ed1/";
/// The model with its two Russian voices; the rest of the repository
/// (other languages) is not needed.
const POKKA_FILES: &[Part] = &[
    Part {
        path: "config.json",
        size: 1_687,
        sha256: "315296e750449ce832c087687698a7d61ffd7b29407d9e45d9b91c1812931cdf",
    },
    Part {
        path: "tokenizer-v5.json",
        size: 961_201,
        sha256: "631b948cc618319785a833f1d210b2d4c4278e7a2690cc0d559578e771036b46",
    },
    Part {
        path: "assets/ru_stress.json.gz",
        size: 2_319_790,
        sha256: "c90d5eb5144d828b1ba92b423ead39d18c765eef3060e3345f5afb5688539901",
    },
    Part {
        path: "assets/en_us.json.gz",
        size: 1_347_651,
        sha256: "321b89f9cb51f374bee52c06d29a12af8bace6319266568d37c61185163f99b0",
    },
    Part {
        path: "assets/en_pos.bin.gz",
        size: 1_217_674,
        sha256: "bc01b62dbef62ebc5620f0b43671598dd4b2543bba663fc7e4ff4c46a21f5327",
    },
    Part {
        path: "assets/LICENSES.md",
        size: 1_729,
        sha256: "d5898d84283c4c819a9fd378bc82f52bda6e7d1181421c2a082b26755b1969c5",
    },
    Part {
        path: "voices/ATTRIBUTION.md",
        size: 7_961,
        sha256: "17b1ce618419fe2aa438b66138e4d65997b3bfd3c0bc01f5ea571c72f81e836a",
    },
    Part {
        path: "voices/voices.json",
        size: 19_620,
        sha256: "59790571d77d2a0755769f8ffa9c86dd56fbc0e2f5da89b153944ced31081058",
    },
    Part {
        path: "voices/presets/ru.safetensors",
        size: 8_616,
        sha256: "dfd2c49b874690cab695c092841577facddf1063d36a2c009642852f34d17783",
    },
    Part {
        path: "voices/presets/ru-f.safetensors",
        size: 8_624,
        sha256: "2f5ef3e780ac2237c9b8bbee7a078979db67bf267f956a0d16363f615a2fd3c6",
    },
    Part {
        path: "model.safetensors",
        size: 151_480_484,
        sha256: "67bc4bab4f51d418e4252bb4cdacfe4f68e52df6de38977519cc12731d7d869c",
    },
];

/// The two recognisers Settings offers.
pub const TINY: &str = "tinyasr";
pub const PRECISE: &str = "gigaam-v4";

pub const ASSETS: &[Asset] = &[
    Asset {
        id: TINY,
        kind: Kind::Stt,
        label: "TinyASR",
        file: "en-ru-uk.tzf.gz",
        size: 33_400_935,
        sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        base: TINYASR,
        unpacked: 38_257_705,
        parts: &[],
    },
    Asset {
        id: PRECISE,
        kind: Kind::Stt,
        label: "GigaAM v4",
        file: "sherpa-onnx-nemo-transducer-punct-giga-am-v4-ru-en-2026-11-28.tar.bz2",
        size: 166_999_918,
        sha256: "e4221f872c942dd8b552df3c855eb7a7a01ab11893a0aceae7578bef2b5b2b23",
        base: ASR_RELEASE,
        unpacked: 0,
        parts: &[],
    },
    Asset {
        id: "silero-vad",
        kind: Kind::Vad,
        label: "Silero VAD",
        file: "silero_vad.onnx",
        size: 643_854,
        sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
        base: ASR_RELEASE,
        unpacked: 0,
        parts: &[],
    },
    Asset {
        id: super::pokka::ID,
        kind: Kind::Tts,
        label: "Pokka Mini",
        file: "pokka-mini-q8",
        size: 157_375_037,
        sha256: "",
        base: POKKA,
        unpacked: 0,
        parts: POKKA_FILES,
    },
    // Offered up to 0.14; whoever has it keeps it as the spare voice.
    Asset {
        id: "supertonic-3",
        kind: Kind::Tts,
        label: "Supertonic 3",
        file: "sherpa-onnx-supertonic-3-tts-int8-2026-05-11.tar.bz2",
        size: 128_774_318,
        sha256: "82fa96f91c4ef8abaae3a14a3f4153facf88bed821d1f7331cec2700f432c427",
        base: TTS_RELEASE,
        unpacked: 0,
        parts: &[],
    },
];

/// Models earlier versions downloaded and this one no longer opens.
const RETIRED: &[&str] = &[
    "sherpa-onnx-nemo-transducer-punct-giga-am-v3-russian-2025-12-16",
    "vits-piper-ru_RU-ruslan-medium",
    "vits-piper-ru_RU-dmitri-medium",
    "vits-piper-ru_RU-irina-medium",
    "vits-piper-ru_RU-denis-medium",
    "vits-piper-ru_RU-dmitri-medium-int8",
    "ggml-large-v3-turbo-q5_0.bin",
    "ggml-small-q8_0.bin",
    "ggml-silero-v6.2.0.bin",
];

fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        std::fs::read_dir(path)
            .map(|d| d.flatten().map(|e| size_of(&e.path())).sum())
            .unwrap_or(0)
    } else {
        meta.len()
    }
}

/// Bytes taken by models of earlier versions.
pub fn retired_size() -> u64 {
    RETIRED.iter().map(|n| size_of(&models_dir().join(n))).sum()
}

/// Delete the models of earlier versions (only the names listed above).
pub fn remove_retired() -> AppResult<()> {
    for name in RETIRED {
        let path = models_dir().join(name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        }
        .map_err(|e| AppError::Storage(format!("Не удалось удалить {name}: {e}")))?;
    }
    Ok(())
}

pub fn asset(id: &str) -> Option<&'static Asset> {
    ASSETS.iter().find(|a| a.id == id)
}

/// The recogniser to use for the one chosen in Settings: itself, or the other
/// one while the chosen one is not downloaded. With neither, the chosen one,
/// so set-up downloads it.
pub fn stt_asset(chosen: &str) -> &'static Asset {
    pick_stt(chosen, |a| a.installed())
}

/// The recogniser for the name, short commands and first glances: the small one
/// whenever it is there, whatever is chosen for whole requests.
pub fn quick_stt(chosen: &str) -> &'static Asset {
    asset(TINY)
        .filter(|a| a.installed())
        .unwrap_or_else(|| stt_asset(chosen))
}

/// The recogniser that reads whole requests once more, for whoever chose the
/// exact one. Not for everybody: with its vocabulary the small one is as good on
/// everyday words (3 lost of 192 against 3, 6 against 5 in noise) and the second
/// reading costs 0.7 s (2026-12-30, `live_desk_words`). GigaAM knows no Ukrainian.
pub fn exact_stt(chosen: &str, language: &str) -> Option<&'static Asset> {
    reads_twice(chosen, language)
        .then(|| asset(PRECISE))
        .flatten()
        .filter(|a| a.installed())
}

fn reads_twice(chosen: &str, language: &str) -> bool {
    chosen == PRECISE && language != "uk"
}

fn pick_stt(chosen: &str, installed: impl Fn(&Asset) -> bool) -> &'static Asset {
    let want = asset(chosen)
        .filter(|a| a.kind == Kind::Stt)
        .unwrap_or_else(|| asset(TINY).expect("catalog"));
    if installed(want) {
        return want;
    }
    ASSETS
        .iter()
        .find(|a| a.kind == Kind::Stt && installed(a))
        .unwrap_or(want)
}

pub fn models_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("dev.jarvis.desktop")
        .join("models")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetInfo {
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    pub size: u64,
    pub installed: bool,
}

pub fn list() -> Vec<AssetInfo> {
    ASSETS
        .iter()
        .map(|a| AssetInfo {
            id: a.id,
            kind: a.kind,
            label: a.label,
            size: a.size,
            installed: a.installed(),
        })
        .collect()
}

/// One file into `part`, kept only when its size and checksum match.
async fn fetch(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    size: u64,
    sha256: &str,
    cancel: &CancellationToken,
    progress: impl Fn(u64, u64),
) -> AppResult<()> {
    let resp = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| {
            AppError::Network(format!("Не удалось скачать модель: {}", e.without_url()))
        })?;
    let mut file = std::fs::File::create(part)
        .map_err(|e| AppError::Storage(format!("Не удалось записать модель: {e}")))?;
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut stream = resp.bytes_stream();
    let mut last_report = Instant::now();
    let result: AppResult<()> = loop {
        let next = tokio::select! {
            _ = cancel.cancelled() => break Err(AppError::Cancelled),
            n = tokio::time::timeout(std::time::Duration::from_secs(60), stream.next()) => n,
        };
        match next {
            Err(_) => {
                break Err(AppError::Timeout(
                    "Загрузка модели остановилась: нет данных 60 с".into(),
                ))
            }
            Ok(None) => break Ok(()),
            Ok(Some(Err(e))) => {
                break Err(AppError::Network(format!(
                    "Загрузка прервалась: {}",
                    e.without_url()
                )))
            }
            Ok(Some(Ok(chunk))) => {
                hasher.update(&chunk);
                if let Err(e) = file.write_all(&chunk) {
                    break Err(AppError::Storage(format!(
                        "Не удалось записать модель: {e}"
                    )));
                }
                done += chunk.len() as u64;
                if last_report.elapsed().as_millis() >= 200 {
                    last_report = Instant::now();
                    progress(done, size);
                }
            }
        }
    };
    drop(file);
    if let Err(e) = result {
        let _ = std::fs::remove_file(part);
        return Err(e);
    }
    progress(done, size);
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if done != size || digest != sha256 {
        let _ = std::fs::remove_file(part);
        return Err(AppError::Network(format!(
            "Файл модели повреждён (получено {done} байт, контрольная сумма не совпала) — попробуйте ещё раз"
        )));
    }
    Ok(())
}

/// Download (and unpack) `a`, reporting `(downloaded, total)` bytes.
pub async fn download(
    a: &'static Asset,
    cancel: CancellationToken,
    progress: impl Fn(u64, u64),
) -> AppResult<PathBuf> {
    if a.installed() {
        return Ok(a.path());
    }
    let dir = models_dir();
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Storage(format!("Папка моделей: {e}")))?;
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))?;
    if !a.parts.is_empty() {
        let folder = a.path();
        let mut before = 0;
        for p in a.parts {
            let dest = folder.join(p.path);
            let io = |e: std::io::Error| AppError::Storage(format!("Папка моделей: {e}"));
            std::fs::create_dir_all(dest.parent().unwrap_or(&folder)).map_err(io)?;
            let part = dest.with_extension("part");
            let url = format!("{}{}/{}", a.base, a.file, p.path);
            fetch(
                &client,
                &url,
                &part,
                p.size,
                p.sha256,
                &cancel,
                |done, _| progress(before + done, a.size),
            )
            .await?;
            std::fs::rename(&part, &dest).map_err(io)?;
            before += p.size;
        }
        std::fs::write(folder.join(".complete"), a.base)
            .map_err(|e| AppError::Storage(e.to_string()))?;
        return Ok(folder);
    }
    let part = dir.join(format!("{}.part", a.file));
    let url = format!("{}{}", a.base, a.file);
    fetch(&client, &url, &part, a.size, a.sha256, &cancel, &progress).await?;
    if a.is_archive() {
        let (src, dest) = (part.clone(), dir.clone());
        let res = tokio::task::spawn_blocking(move || unpack(&src, &dest))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        let _ = std::fs::remove_file(&part);
        res?;
        std::fs::write(a.path().join(".complete"), a.sha256)
            .map_err(|e| AppError::Storage(e.to_string()))?;
    } else if a.is_gzip() {
        let (src, dest, want) = (part.clone(), a.path(), a.unpacked);
        let res = tokio::task::spawn_blocking(move || gunzip(&src, &dest, want))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        let _ = std::fs::remove_file(&part);
        res?;
    } else {
        std::fs::rename(&part, a.path())
            .map_err(|e| AppError::Storage(format!("Не удалось сохранить модель: {e}")))?;
    }
    Ok(a.path())
}

/// Unpack one verified .gz file; it takes its name only once it is whole.
fn gunzip(src: &Path, dest: &Path, want: u64) -> AppResult<()> {
    let io = |e: std::io::Error| AppError::Storage(format!("Не удалось распаковать модель: {e}"));
    let tmp = dest.with_extension("unpacking");
    let mut out = std::fs::File::create(&tmp).map_err(io)?;
    let file = std::io::BufReader::new(std::fs::File::open(src).map_err(io)?);
    let mut gz = flate2::read::GzDecoder::new(file).take(want + 1);
    let done = std::io::copy(&mut gz, &mut out).map_err(io)?;
    drop(out);
    if done != want {
        let _ = std::fs::remove_file(&tmp);
        return Err(AppError::Storage(
            "Распакованная модель повреждена, попробуйте скачать ещё раз".into(),
        ));
    }
    std::fs::rename(&tmp, dest).map_err(io)
}

/// Unpack a verified .tar.bz2 into `dest`, refusing entries that would
/// escape it.
fn unpack(archive: &Path, dest: &Path) -> AppResult<()> {
    let f = std::fs::File::open(archive).map_err(|e| AppError::Storage(e.to_string()))?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(std::io::BufReader::new(f)));
    for entry in tar
        .entries()
        .map_err(|e| AppError::Storage(format!("Архив модели: {e}")))?
    {
        let mut entry = entry.map_err(|e| AppError::Storage(format!("Архив модели: {e}")))?;
        // `unpack_in` rejects absolute paths and `..` components.
        entry
            .unpack_in(dest)
            .map_err(|e| AppError::Storage(format!("Не удалось распаковать модель: {e}")))?;
    }
    Ok(())
}

/// First file in `dir` whose name matches, preferring the int8 variant.
pub fn find_file(dir: &Path, prefix: &str, ext: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(ext))
        })
        .collect();
    found.sort_by_key(|p| !p.to_string_lossy().contains(".int8."));
    found.into_iter().next()
}

/// A path string sherpa-onnx can open: it takes narrow (ANSI code page)
/// paths on Windows, so profile folders with Cyrillic names go through the
/// 8.3 short form.
#[cfg(windows)]
pub fn native_path(path: &Path) -> AppResult<String> {
    let s = path
        .to_str()
        .ok_or_else(|| AppError::Storage("Некорректный путь к модели".into()))?;
    if s.is_ascii() {
        return Ok(s.to_string());
    }
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide = HSTRING::from(path.as_os_str());
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetShortPathNameW(&wide, Some(&mut buf)) } as usize;
    match String::from_utf16(buf.get(..n).unwrap_or_default()) {
        Ok(short) if n > 0 && short.is_ascii() => Ok(short),
        _ => Err(AppError::Storage(format!(
            "Путь к моделям содержит символы, которые не поддерживает движок речи: {}",
            path.display()
        ))),
    }
}

#[cfg(target_os = "macos")]
pub fn native_path(path: &Path) -> AppResult<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| AppError::Storage("Некорректный путь к модели".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        for a in ASSETS {
            assert!(a.size > 0);
            if a.parts.is_empty() {
                assert_eq!(a.sha256.len(), 64, "{}", a.id);
                continue;
            }
            assert_eq!(a.size, a.parts.iter().map(|p| p.size).sum::<u64>());
            for p in a.parts {
                assert_eq!(p.sha256.len(), 64, "{}", p.path);
                assert!(!p.path.contains("..") && !p.path.starts_with('/'));
            }
        }
        assert!(asset(PRECISE).unwrap().is_archive());
        let tiny = asset(TINY).unwrap();
        assert!(!tiny.is_archive() && tiny.unpacked > tiny.size);
        assert!(tiny.path().ends_with("en-ru-uk.tzf"));
        assert!(!asset("silero-vad").unwrap().is_archive());
        assert!(asset("silero-vad")
            .unwrap()
            .path()
            .ends_with("silero_vad.onnx"));
    }

    #[test]
    fn two_recognisers_and_the_offline_voice_with_its_spare() {
        let ids = |k| {
            ASSETS
                .iter()
                .filter(|a| a.kind == k)
                .map(|a| a.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Kind::Stt), [TINY, PRECISE]);
        assert_eq!(ids(Kind::Tts), [super::super::pokka::ID, "supertonic-3"]);
        // Nothing still in use is ever cleaned away.
        for a in ASSETS {
            let name = a.path().file_name().unwrap().to_string_lossy().to_string();
            assert!(!RETIRED.contains(&name.as_str()), "{name}");
        }
    }

    #[test]
    fn the_other_recogniser_serves_until_the_chosen_one_is_there() {
        assert_eq!(pick_stt(TINY, |_| true).id, TINY);
        assert_eq!(pick_stt(PRECISE, |_| true).id, PRECISE);
        assert_eq!(pick_stt(TINY, |a| a.id == PRECISE).id, PRECISE);
        assert_eq!(pick_stt(PRECISE, |a| a.id == TINY).id, TINY);
        assert_eq!(pick_stt(PRECISE, |_| false).id, PRECISE);
        // The second reading is only for whoever asked for it.
        assert!(reads_twice(PRECISE, "ru"));
        assert!(!reads_twice(TINY, "ru"));
        assert!(!reads_twice(PRECISE, "uk"));
        assert_eq!(pick_stt("gigaam-v3", |_| false).id, TINY);
        assert_eq!(pick_stt("supertonic-3", |_| true).id, TINY);
    }

    #[test]
    fn gzip_is_kept_only_when_whole() {
        let dir = std::env::temp_dir().join(format!("jarvis-gz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dest) = (dir.join("m.gz"), dir.join("m.tzf"));
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&[7u8; 5000]).unwrap();
        std::fs::write(&src, enc.finish().unwrap()).unwrap();
        assert!(gunzip(&src, &dest, 4999).is_err());
        assert!(gunzip(&src, &dest, 5001).is_err());
        assert!(!dest.exists());
        gunzip(&src, &dest, 5000).unwrap();
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), 5000);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn find_prefers_int8() {
        let dir = std::env::temp_dir().join(format!("jarvis-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["encoder.onnx", "encoder.int8.onnx", "decoder.onnx"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        assert!(find_file(&dir, "encoder", ".onnx")
            .unwrap()
            .ends_with("encoder.int8.onnx"));
        assert!(find_file(&dir, "decoder", ".onnx")
            .unwrap()
            .ends_with("decoder.onnx"));
        assert!(find_file(&dir, "joiner", ".onnx").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
