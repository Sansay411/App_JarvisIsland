//! Reproducible Track 3 benchmark: prompt/tool token footprint, fast-path
//! coverage & latency, TTS first-clause flush threshold, and live Jarvis Cloud
//! TTFT / total latency.
//!
//! Run offline deterministic metrics:
//!   cargo test --lib track3_bench_local -- --nocapture
//! Run live Jarvis Cloud online benchmark (uses default jarvis-cloud preset):
//!   cargo test --lib track3_bench_cloud -- --ignored --nocapture
//! Run the Russian quality suite against a running Ollama with qwen2.5:3b:
//!   cargo test --lib track3_quality_eval_ollama -- --ignored --nocapture

use std::{hint::black_box, time::Instant};

use super::fast::{self, Fast};
use super::prompt::{self, PromptInputs};
use crate::ai::types::{ChatMessage, Completion, Role, StreamDelta, ToolSpec};
use crate::ai::OpenAiCompatible;
use crate::store::settings::Settings;
use crate::store::Memory;
use crate::tools::{
    builtin_specs, compact_offline_spec, compact_online_spec, COMPACT_OFFLINE_TOOLS,
};
use crate::voice::phrases::{speakable, PhraseSplitter};

/// Rough token estimate (~3.5 UTF-8 bytes per token for mixed EN/RU + JSON).
fn est_tokens(bytes: usize) -> usize {
    bytes.div_ceil(4)
}

fn specs_json_bytes(specs: &[ToolSpec]) -> usize {
    let tools: Vec<serde_json::Value> = specs
        .iter()
        .map(|s| {
            serde_json::json!({
                "type": "function",
                "function": {
                    "name": s.name,
                    "description": s.description,
                    "parameters": s.parameters,
                }
            })
        })
        .collect();
    serde_json::to_string(&tools).map(|s| s.len()).unwrap_or(0)
}

#[test]
fn track3_bench_local() {
    let settings = Settings::default();
    let all_specs = builtin_specs();
    let all_names: Vec<&str> = all_specs.iter().map(|s| s.name.as_str()).collect();

    let mut compact_specs: Vec<ToolSpec> = all_specs
        .iter()
        .filter(|s| COMPACT_OFFLINE_TOOLS.contains(&s.name.as_str()))
        .cloned()
        .collect();
    for s in &mut compact_specs {
        compact_offline_spec(s);
    }
    let compact_names: Vec<&str> = compact_specs.iter().map(|s| s.name.as_str()).collect();

    let mem_0: Vec<Memory> = vec![];
    let mem_20: Vec<Memory> = (0..20)
        .map(|i| Memory {
            id: i + 1,
            text: format!(
                "Пользователь работает над проектом Jarvis #{i} и предпочитает короткие ответы"
            ),
            created_at: "2026-12-01".into(),
        })
        .collect();
    let mem_120: Vec<Memory> = (0..120)
        .map(|i| Memory {
            id: i + 1,
            text: format!(
                "Пользователь работает над проектом Jarvis #{i} и предпочитает короткие ответы"
            ),
            created_at: "2026-12-01".into(),
        })
        .collect();

    let sys_full_0 = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &mem_0,
        lessons: &[],
        skills: &[],
        tools: &all_names,
        home: None,
        voice: false,
        compact: false,
    });
    let sys_full_20 = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &mem_20,
        lessons: &[],
        skills: &[],
        tools: &all_names,
        home: None,
        voice: false,
        compact: false,
    });
    let sys_full_120 = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &mem_120,
        lessons: &[],
        skills: &[],
        tools: &all_names,
        home: None,
        voice: false,
        compact: false,
    });
    let sys_compact = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &mem_20,
        lessons: &[],
        skills: &[],
        tools: &compact_names,
        home: None,
        voice: false,
        compact: true,
    });
    let sys_smalltalk = prompt::smalltalk_system_prompt(&settings, true);
    let sys_knowledge = prompt::knowledge_system_prompt(&settings, &mem_0, true);
    let sys_knowledge_12 = prompt::knowledge_system_prompt(&settings, &mem_20, true);

    let full_tools_bytes = specs_json_bytes(&all_specs);
    let mut online_compact_specs = all_specs.clone();
    for s in &mut online_compact_specs {
        compact_online_spec(s);
    }
    let online_compact_bytes = specs_json_bytes(&online_compact_specs);
    let compact_tools_bytes = specs_json_bytes(&compact_specs);

    println!("\n=== TRACK 3 LOCAL BENCHMARK ===");
    println!(
        "Built-in tools count: {} (compact offline: {})",
        all_specs.len(),
        compact_specs.len()
    );
    println!(
        "System prompt (full, 0 mem):   {} B (~{} tok)",
        sys_full_0.len(),
        est_tokens(sys_full_0.len())
    );
    println!(
        "System prompt (full, 20 mem):  {} B (~{} tok)",
        sys_full_20.len(),
        est_tokens(sys_full_20.len())
    );
    println!(
        "System prompt (full, 120 mem): {} B (~{} tok)",
        sys_full_120.len(),
        est_tokens(sys_full_120.len())
    );
    println!(
        "System prompt (compact, 20m):  {} B (~{} tok)",
        sys_compact.len(),
        est_tokens(sys_compact.len())
    );
    println!(
        "System prompt (knowledge):     {} B (~{} tok)",
        sys_knowledge.len(),
        est_tokens(sys_knowledge.len())
    );
    println!(
        "System prompt (knowledge, 12 recent mem): {} B (~{} tok)",
        sys_knowledge_12.len(),
        est_tokens(sys_knowledge_12.len())
    );
    println!(
        "System prompt (smalltalk):     {} B (~{} tok)",
        sys_smalltalk.len(),
        est_tokens(sys_smalltalk.len())
    );
    println!(
        "Tool schemas (raw all {}):     {} B (~{} tok)",
        all_specs.len(),
        full_tools_bytes,
        est_tokens(full_tools_bytes)
    );
    println!(
        "Tool schemas (online compact {}): {} B (~{} tok)",
        online_compact_specs.len(),
        online_compact_bytes,
        est_tokens(online_compact_bytes)
    );
    println!(
        "Tool schemas (offline compact {}): {} B (~{} tok)",
        compact_specs.len(),
        compact_tools_bytes,
        est_tokens(compact_tools_bytes)
    );
    println!(
        "Total fixed overhead (online compact, 20 mem + all tools): {} B (~{} tok)",
        sys_full_20.len() + online_compact_bytes,
        est_tokens(sys_full_20.len() + online_compact_bytes)
    );

    // Representative Russian scenarios: quick commands, math/time, smalltalk, questions, multi-step.
    let scenarios = [
        ("quick_cmd", "громкость 30"),
        ("quick_cmd", "поставь на паузу"),
        ("quick_cmd", "следующий трек"),
        ("quick_cmd", "таймер на 5 минут"),
        ("quick_cmd", "который час"),
        ("quick_cmd", "какое сегодня число"),
        ("quick_math", "сколько будет 15 * 24"),
        ("quick_math", "сколько будет 15 процентов от 2400"),
        ("quick_math", "128 + 256"),
        ("smalltalk", "привет"),
        ("smalltalk", "спасибо"),
        ("question", "что такое квантовая запутанность?"),
        ("question", "объясни разницу между REST и GraphQL"),
        ("question", "как сварить гречку?"),
        (
            "multi_step",
            "найди PDF в загрузках и поставь таймер на 5 минут",
        ),
        ("multi_step", "открой браузер и проверь погоду"),
    ];

    let t0 = Instant::now();
    let mut zero_token_hits = 0usize;
    let mut smalltalk_hits = 0usize;
    for (cat, phrase) in scenarios {
        let route = match fast::command(phrase) {
            Some(Fast::Reply(_)) => {
                zero_token_hits += 1;
                "fast_reply (0 tok)"
            }
            Some(Fast::Call(_)) => {
                zero_token_hits += 1;
                "fast_tool (0 tok)"
            }
            Some(Fast::SmallTalk(_)) => {
                smalltalk_hits += 1;
                "smalltalk (~250 tok)"
            }
            None if fast::is_pure_knowledge_question(phrase) => "knowledge (0 tools)",
            None => "full_llm",
        };
        println!("  [{cat:10}] {phrase:<48} -> {route}");
    }
    let elapsed_us = t0.elapsed().as_micros();
    println!(
        "Fast-path routing: {}/{} zero-token, {} smalltalk, total {} us ({} us/phrase)",
        zero_token_hits,
        scenarios.len(),
        smalltalk_hits,
        elapsed_us,
        elapsed_us / scenarios.len() as u128
    );

    const RUNS: usize = 100;
    let elapsed = |start: Instant| start.elapsed().as_secs_f64() * 1_000_000.0 / RUNS as f64;
    let t0 = Instant::now();
    for _ in 0..RUNS {
        black_box(fast::command(black_box("громкость 30")));
    }
    println!(
        "Setup fast::command mean ({RUNS} iterations): {:.2} us",
        elapsed(t0)
    );

    let t0 = Instant::now();
    for _ in 0..RUNS {
        let mut specs = all_specs.clone();
        for spec in &mut specs {
            compact_online_spec(spec);
        }
        let names: Vec<_> = specs.iter().map(|s| s.name.as_str()).collect();
        black_box(quality_full_prompt(&settings, &mem_20, &names));
        black_box(specs);
    }
    println!(
        "Setup full prompt + {} compact schemas mean ({RUNS} iterations, no IO): {:.2} us",
        all_specs.len(),
        elapsed(t0)
    );

    // Commas at 18 and 30, followed by a space (one more streamed char).
    let sample = "Важнейшие новости, всё готово, можно идти.";
    let mut first_flush = None;
    let t0 = Instant::now();
    for _ in 0..RUNS {
        let mut splitter = PhraseSplitter::default();
        first_flush = sample
            .char_indices()
            .enumerate()
            .find_map(|(i, (pos, ch))| {
                let delta = &sample[pos..pos + ch.len_utf8()];
                (!black_box(splitter.push(delta)).is_empty()).then_some(i + 1)
            });
    }
    println!("TTS PhraseSplitter first-clause flush: {first_flush:?} streamed chars vs 31 at old threshold 24 (same fixture); {:.2} us mean ({RUNS} iterations; no audio)", elapsed(t0));
}

fn quality_full_prompt(settings: &Settings, memories: &[Memory], tools: &[&str]) -> String {
    prompt::system_prompt(&PromptInputs {
        settings,
        memories,
        lessons: &[],
        skills: &[],
        tools,
        home: None,
        voice: false,
        compact: false,
    })
}

async fn quality_request(
    client: &OpenAiCompatible,
    id: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    max_out: u32,
) -> Completion {
    let cancel = tokio_util::sync::CancellationToken::new();
    let start = Instant::now();
    let mut first = None;
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        client.complete(messages, tools, &cancel, Some(max_out), |delta| {
            if matches!(delta, StreamDelta::ToolCallStarted { .. })
                || matches!(delta, StreamDelta::Text(ref t) if !t.is_empty())
            {
                first.get_or_insert(start.elapsed().as_millis());
            }
        }),
    )
    .await
    .unwrap_or_else(|e| panic!("{id}: {e}"))
    .unwrap_or_else(|e| panic!("{id}: {e}"));
    println!(
        "{id} ttft_ms={first:?} total_ms={} prompt_tokens={:?} completion_tokens={:?} finish={:?}",
        start.elapsed().as_millis(),
        result.usage.as_ref().map(|u| u.prompt_tokens),
        result.usage.as_ref().map(|u| u.completion_tokens),
        result.finish_reason
    );
    result
}

fn russian_reply(text: &str) -> bool {
    text.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё'))
}

#[tokio::test]
#[ignore]
async fn track3_quality_eval_ollama() {
    let client = OpenAiCompatible::new(
        "http://127.0.0.1:11434/v1".into(),
        Some("ollama".into()),
        "qwen2.5:3b".into(),
        false,
        0.2,
    );
    let mut settings = Settings::default();
    settings.persona.user_name = "Артём".into();
    settings.persona.address = "ty".into();
    let memories: Vec<_> = [
        "Живёт в Алматы",
        "Любит сырники на завтрак",
        "Вчера просил подготовить отчёт по релизу",
        "Работает над проектом Jarvis на Rust",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, text)| Memory {
        id: (i + 1) as i64,
        text: text.into(),
        created_at: String::new(),
    })
    .collect();
    let tool_cases = [
        ("Установи громкость на 30 процентов", "system_volume"),
        (
            "Поставь яркость экрана на 60 процентов",
            "display_brightness",
        ),
        ("Открой калькулятор", "app_launch"),
        (
            "Напомни через десять минут позвонить маме",
            "reminder_create",
        ),
        ("Перечисли открытые окна", "windows_list"),
        ("Прочитай буфер обмена", "clipboard_read"),
        ("Найди PDF в папке Загрузки", "files_search"),
        ("Поставь музыку на паузу", "media_control"),
        ("Переведи выделенное на английский", "selection_grab"),
        ("Запомни, что я предпочитаю чай без сахара", "memory_save"),
    ];
    // Same ToolSpecs as Registry; do not dispatch any calls to the desktop.
    let mut raw = builtin_specs();
    raw.retain(|s| {
        tool_cases.iter().any(|(_, name)| *name == s.name)
            || matches!(s.name.as_str(), "file_read" | "memory_forget")
    });
    raw.sort_by(|a, b| a.name.cmp(&b.name));
    let names: Vec<_> = raw.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), 12);
    let mut compact = raw.clone();
    for spec in &mut compact {
        compact_online_spec(spec);
    }
    println!(
        "Tools: {} raw_bytes={} compact_bytes={}",
        raw.len(),
        specs_json_bytes(&raw),
        specs_json_bytes(&compact)
    );
    quality_request(
        &client,
        "warmup",
        &[ChatMessage::text(
            Role::User,
            "Ответь одним словом: привет.",
        )],
        &[],
        16,
    )
    .await;
    let full = quality_full_prompt(&settings, &memories, &names);
    let knowledge = prompt::knowledge_system_prompt(&settings, &memories, false);
    let mut tool_score = [0; 2];
    for (i, (question, expected)) in tool_cases.iter().enumerate() {
        let messages = [
            ChatMessage::text(Role::System, full.clone()),
            ChatMessage::text(Role::User, *question),
        ];
        for variant in [i % 2, 1 - i % 2] {
            let (label, specs) = if variant == 0 {
                ("raw", &raw)
            } else {
                ("compact", &compact)
            };
            let id = format!("tool.{}.{}", i + 1, label);
            let result = quality_request(&client, &id, &messages, specs, 256).await;
            let calls = &result.message.tool_calls;
            let correct = calls.len() == 1 && calls[0].name == *expected;
            tool_score[variant] += usize::from(correct);
            let actual: Vec<_> = calls.iter().map(|c| (&c.name, &c.arguments)).collect();
            println!(
                "{id} expected={expected} actual={actual:?} correct={correct} text={:?}",
                result.message.joined_text()
            );
        }
    }
    println!(
        "Tool selection: raw={}/{} compact={}/{}",
        tool_score[0],
        tool_cases.len(),
        tool_score[1],
        tool_cases.len()
    );

    let facts: &[(&str, &[&str])] = &[
        ("что такое рекурсия", &["сам"]),
        ("в чем разница между TCP и UDP", &["tcp", "udp", "достав"]),
        ("объясни что такое REST API", &["rest", "api"]),
        ("как работает HTTPS", &["https", "шифр"]),
        ("переведи на английский: доброе утро", &["good morning"]),
        ("почему небо голубое", &["рассе", "свет"]),
    ];
    let personal: &[(&str, &[&str])] = &[
        ("как меня зовут", &["артем"]),
        ("что я просил вчера", &["отчет", "релиз"]),
        ("в каком городе я живу", &["алматы"]),
        ("что я люблю на завтрак", &["сырник"]),
        ("объясни мой проект", &["jarvis", "rust"]),
    ];
    for (group, cases, system, route) in [
        ("knowledge", facts, &knowledge, true),
        ("memory", personal, &full, false),
    ] {
        let mut scored = 0;
        for (i, (question, required)) in cases.iter().enumerate() {
            let id = format!("{group}.{}", i + 1);
            assert_eq!(
                fast::is_pure_knowledge_question(question),
                route,
                "{id}: {question}"
            );
            let messages = [
                ChatMessage::text(Role::System, system.clone()),
                ChatMessage::text(Role::User, *question),
            ];
            let answer = quality_request(&client, &id, &messages, &[], 256)
                .await
                .message
                .joined_text();
            let norm = answer.to_lowercase().replace('ё', "е");
            let correct = required.iter().all(|word| norm.contains(word))
                && (required.contains(&"good morning") || russian_reply(&answer));
            scored += usize::from(correct);
            println!("{id} keyword_check={correct} {answer:?}");
        }
        println!("{group} keyword check: {scored}/{}", cases.len());
    }

    let history = [
        (Role::User, "Продолжим разбирать Rust, только без сложной теории."),
        (Role::Assistant, "Хорошо, начнём с понятного примера."),
        (Role::User, "Используй имя переменной «s» для строки."),
        (Role::User, "Что такое владение в Rust?"),
        (Role::Assistant, "У значения есть один владелец. Когда владелец выходит из области видимости, значение освобождается. При перемещении меняется владелец."),
    ];
    for (i, question) in [
        "а можешь объяснить ещё проще?",
        "приведи один короткий пример",
        "что происходит при выходе владельца из области видимости?",
        "что значит «перемещении» здесь?",
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("history.{}", i + 1);
        let mut messages = vec![ChatMessage::text(Role::System, knowledge.clone())];
        messages.extend(
            history
                .iter()
                .map(|(role, text)| ChatMessage::text(*role, *text)),
        );
        messages.push(ChatMessage::text(Role::User, question));
        let result = quality_request(&client, &id, &messages, &[], 256).await;
        println!(
            "{id} route={} (knowledge history tested directly) {:?}",
            fast::is_pure_knowledge_question(question),
            result.message.joined_text()
        );
    }

    let fixtures = [
        ("1. **Температура:** 22°C.", "Температура: 22 градусов."),
        ("- **Влажность:** 45%.", "Влажность: 45 процентов."),
        ("# Цена: `500₽`.", "Цена: 500 рублей."),
    ];
    for (written, spoken) in fixtures {
        assert_eq!(speakable(written), spoken);
    }
    let system = prompt::knowledge_system_prompt(&settings, &memories, true);
    let mut voice_score = 0;
    for (i, question) in [
        "Скажи, какая температура в комнате, если термометр показывает 22°C.",
        "Влажность 45%. Скажи это по-русски вслух.",
        "Покупка стоит 500₽. Озвучь цену.",
        "Что такое рекурсия? Ответь голосом, коротко.",
        "Почему ночью холоднее, чем днём? Объясни как в разговоре.",
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("voice.{}", i + 1);
        let messages = [
            ChatMessage::text(Role::System, system.clone()),
            ChatMessage::text(Role::User, question),
        ];
        let raw = quality_request(&client, &id, &messages, &[], 256)
            .await
            .message
            .joined_text();
        let spoken = speakable(&raw);
        let count = spoken
            .split(['.', '!', '?', '…'])
            .filter(|s| !s.trim().is_empty())
            .count();
        let clean = !["**", "`", "#", "- ", "%", "°C", "°С", "₽"]
            .iter()
            .any(|marker| spoken.contains(marker));
        let correct = russian_reply(&spoken) && clean && (1..=3).contains(&count);
        voice_score += usize::from(correct);
        println!(
            "{id} clean={clean} sentences={count} passed={correct} raw={raw:?} spoken={spoken:?}"
        );
    }
    println!(
        "Voice clean + short + Russian: {voice_score}/5, unit normalization fixtures: {}/{}",
        fixtures.len(),
        fixtures.len()
    );
}

#[tokio::test]
#[ignore]
async fn track3_bench_cloud() {
    let token = crate::cloud::token().await.expect("jarvis cloud token");
    let client = OpenAiCompatible::new(
        crate::cloud::API.to_string(),
        Some(token),
        "deepseek-flash".to_string(),
        false,
        0.3,
    );
    let settings = Settings::default();
    let all_specs = builtin_specs();
    let all_names: Vec<&str> = all_specs.iter().map(|s| s.name.as_str()).collect();
    let sys_full = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &[],
        lessons: &[],
        skills: &[],
        tools: &all_names,
        home: None,
        voice: true,
        compact: false,
    });
    let cancel = tokio_util::sync::CancellationToken::new();

    println!("\n=== TRACK 3 LIVE JARVIS CLOUD BENCHMARK (deepseek-flash) ===");

    // 1. Full prompt + all tools on a knowledge question (voice)
    let msgs_full = vec![
        ChatMessage::text(Role::System, sys_full),
        ChatMessage::text(
            Role::User,
            format!(
                "Что такое квантовая запутанность? Объясни кратко.\n\n{}",
                prompt::voice_note()
            ),
        ),
    ];
    let t0 = Instant::now();
    let mut ttft_ms = None;
    let res = client
        .complete(&msgs_full, &all_specs, &cancel, Some(512), |d| {
            if matches!(d, StreamDelta::Text(_)) && ttft_ms.is_none() {
                ttft_ms = Some(t0.elapsed().as_millis());
            }
        })
        .await
        .expect("cloud full");
    let total_ms = t0.elapsed().as_millis();
    println!(
        "[full_prompt + {} tools] TTFT={:?}ms total={}ms reply_chars={}",
        all_specs.len(),
        ttft_ms,
        total_ms,
        res.message.joined_text().chars().count()
    );

    // 2. Knowledge prompt with 0 tools on the same question
    let msgs_light = vec![
        ChatMessage::text(
            Role::System,
            prompt::knowledge_system_prompt(&settings, &[], true),
        ),
        ChatMessage::text(
            Role::User,
            "Что такое квантовая запутанность? Объясни кратко.",
        ),
    ];
    let t1 = Instant::now();
    let mut ttft_light = None;
    let res_light = client
        .complete(&msgs_light, &[], &cancel, Some(512), |d| {
            if matches!(d, StreamDelta::Text(_)) && ttft_light.is_none() {
                ttft_light = Some(t1.elapsed().as_millis());
            }
        })
        .await
        .expect("cloud light");
    let total_light = t1.elapsed().as_millis();
    println!(
        "[light_prompt + 0 tools]  TTFT={:?}ms total={}ms reply_chars={}",
        ttft_light,
        total_light,
        res_light.message.joined_text().chars().count()
    );
}
