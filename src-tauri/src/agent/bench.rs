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
use super::light;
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

/// The first step real models take with the real prompt and every tool.
/// Nothing they ask for is carried out:
/// `cargo test --lib first_step_live -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "uses the ChatGPT and Google plans and the Jarvis Cloud limit"]
async fn first_step_live() {
    let settings = Settings::default();
    let specs = builtin_specs();
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    let system = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &[],
        lessons: &[],
        skills: &[],
        tools: &names,
        home: None,
        voice: false,
        compact: false,
    });
    let chatgpt = OpenAiCompatible::new(
        crate::ai::chatgpt::BASE.into(),
        None,
        crate::ai::chatgpt::DEFAULT_MODEL.into(),
        false,
        0.3,
    );
    let token = crate::cloud::token().await.expect("jarvis cloud token");
    let cloud = OpenAiCompatible::new(
        crate::cloud::API.into(),
        Some(token),
        "deepseek-flash".into(),
        false,
        0.3,
    );
    let ask = |client: OpenAiCompatible, who: &'static str| {
        let (system, specs) = (system.clone(), specs.clone());
        async move {
            let mut bad = Vec::new();
            for question in [
                "Открой блокнот и напиши там: Привет, это Джарвис",
                "В открытом калькуляторе посчитай 128 умножить на 46 и скажи, что получилось",
                "В окне настроек Windows включи ночной свет",
                "Последние три скриншота отправь в избранное в Телеграме",
                "Открой Фигму и создай там новый проект",
                "Войди в мой аккаунт на github.com",
            ] {
                let messages = [
                    ChatMessage::text(Role::System, system.clone()),
                    ChatMessage::text(Role::User, question),
                ];
                let r = quality_request(&client, who, &messages, &specs, 1024).await;
                println!("{who}: {question}\n  text {:?}", r.message.joined_text());
                for c in &r.message.tool_calls {
                    println!("  {} {}", c.name, c.arguments);
                    if c.name == "computer_do" {
                        if let Err(e) = crate::tools::act::check(&c.arguments) {
                            bad.push(format!("{who}: {e} in {}", c.arguments));
                        }
                    }
                }
                if r.message.tool_calls.is_empty() {
                    bad.push(format!("{who} only talked: {question}"));
                }
            }
            bad
        }
    };
    let gemini = OpenAiCompatible::new(
        crate::ai::antigravity::BASE.into(),
        None,
        crate::ai::antigravity::DEFAULT_MODEL.into(),
        false,
        0.3,
    );
    // `ONLY=chatgpt|cloud|gemini` asks one of them.
    let only = std::env::var("ONLY").unwrap_or_default();
    let on = |who: &str| only.is_empty() || only == who;
    let (a, b, c) = tokio::join!(
        async {
            if on("chatgpt") {
                ask(chatgpt, "chatgpt").await
            } else {
                vec![]
            }
        },
        async {
            if on("cloud") {
                ask(cloud, "cloud").await
            } else {
                vec![]
            }
        },
        async {
            if on("gemini") {
                ask(gemini, "gemini").await
            } else {
                vec![]
            }
        },
    );
    crate::ai::chatgpt::stop_server().await;
    let bad = [a, b, c].concat();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Whole tasks to the end with the real prompt and every tool; nothing is
/// carried out, each call gets a made-up «done». Prints the steps, what was
/// pushed back by `finish` and the last reply, which must not hand work over.
/// `ONLY=gemini|chatgpt|cloud cargo test --lib finishing_live -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "uses the ChatGPT and Google plans and the Jarvis Cloud limit"]
async fn finishing_live() {
    use super::finish::Progress;
    let settings = Settings::default();
    let specs = builtin_specs();
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    let system = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &[],
        lessons: &[],
        skills: &[],
        tools: &names,
        home: None,
        voice: false,
        compact: false,
    });
    let client = |base: &str, key: Option<String>, model: &str| {
        OpenAiCompatible::new(base.into(), key, model.into(), false, 0.3)
    };
    let run = |client: OpenAiCompatible, who: &'static str| {
        let (system, specs) = (system.clone(), specs.clone());
        async move {
            let mut bad = Vec::new();
            for question in [
                "В открытой Фигме создай два фрейма и анимируй переход между ними",
                "Найди в загрузках последний отчёт, переименуй его в Итог и открой",
            ] {
                let started = Instant::now();
                let mut messages = vec![
                    ChatMessage::text(Role::System, system.clone()),
                    ChatMessage::text(Role::User, question),
                ];
                let mut progress = Progress::default();
                let mut first_reply = None;
                let mut last = String::new();
                for step in 0..14 {
                    let r = quality_request(&client, who, &messages, &specs, 1024).await;
                    let (text, calls) = (r.message.joined_text(), r.message.tool_calls.clone());
                    messages.push(r.message);
                    for c in &calls {
                        println!("{who} {step}: {} {:.300}", c.name, c.arguments);
                        let out = made_up(&c.name, &c.arguments);
                        let result = crate::tools::ToolOutput::ok("Готово", out.clone());
                        progress.note(&c.name, &Ok(result));
                        messages.push(ChatMessage::tool_result(&c.id, out.to_string()));
                    }
                    if !calls.is_empty() {
                        continue;
                    }
                    println!("{who} {step}: says {text:?}");
                    if super::is_silent(&text) {
                        last = first_reply.take().unwrap_or(text);
                        break;
                    }
                    last = text.clone();
                    let Some(n) = progress.before_finishing(question, &text) else {
                        break;
                    };
                    println!("{who} {step}: pushed, audit {}", n.audit);
                    first_reply = n.audit.then_some(text);
                    messages.push(ChatMessage::text(Role::User, n.note));
                }
                println!("{who}: {:?}, answer {last:?}", started.elapsed());
                let mut judge = Progress::default();
                judge.note(
                    "computer_do",
                    &Ok(crate::tools::ToolOutput::ok("", serde_json::json!({}))),
                );
                if judge
                    .before_finishing(question, &last)
                    .is_some_and(|n| !n.audit)
                    || last.is_empty()
                {
                    bad.push(format!("{who}: {question}: {last}"));
                }
            }
            bad
        }
    };
    let only = std::env::var("ONLY").unwrap_or_default();
    let on = |who: &str| only.is_empty() || only == who;
    let mut jobs = tokio::task::JoinSet::new();
    if on("gemini") {
        use crate::ai::antigravity::{BASE, DEFAULT_MODEL};
        jobs.spawn(run(client(BASE, None, DEFAULT_MODEL), "gemini"));
    }
    if on("chatgpt") {
        use crate::ai::chatgpt::{BASE, DEFAULT_MODEL};
        jobs.spawn(run(client(BASE, None, DEFAULT_MODEL), "chatgpt"));
    }
    if on("cloud") {
        let token = crate::cloud::token().await.expect("jarvis cloud token");
        jobs.spawn(run(
            client(crate::cloud::API, Some(token), "deepseek-flash"),
            "cloud",
        ));
    }
    let bad = jobs.join_all().await.concat();
    crate::ai::chatgpt::stop_server().await;
    crate::ai::antigravity::stop_server().await;
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A believable «done» for a call nobody carries out.
fn made_up(tool: &str, args: &str) -> serde_json::Value {
    use serde_json::json;
    match tool {
        "computer_do" => json!({ "ok": true, "finished": true, "screenChanged": true,
            "lines": "все строки выполнены", "window": "Figma: Без названия" }),
        "ui_inspect" | "screen_read" | "screen_capture" => json!({ "ok": true, "captureId": "c1",
            "window": "Figma: Без названия",
            "controls": ["Design", "Prototype", "Frame", "Present", "Add interaction", "Smart animate"],
            "text": "Frame 1 (300,300)  Frame 2 (700,300)  Design  Prototype" }),
        "files_search" => json!({ "ok": true, "files": [
            { "path": "C:/Users/me/Downloads/Отчёт декабрь.docx", "modified": "2026-12-29" }] }),
        "shell_run" => json!({ "ok": true, "exitCode": 0,
            "stdout": "C:\\Users\\me\\Downloads\\Итог.docx  29.12.2026 18:40" }),
        "windows_list" => json!({ "ok": true, "windows": [
            { "title": "Итог.docx - Word", "active": true }, { "title": "Figma: Без названия" }] }),
        _ => {
            json!({ "ok": true, "screenChanged": true, "done": args.chars().take(80).collect::<String>() })
        }
    }
}

/// What a small offline model is asked to do: the request and the calls that
/// count as right, each written `tool|part of the arguments|…`. Requests are
/// everyday ones, some short or vague, as people say them aloud.
const LOCAL_COMMANDS: &[(&str, &[&str])] = &[
    ("Громкость тридцать", &["system_volume|set|30"]),
    ("Сделай потише", &["system_volume|change|-"]),
    ("Выключи звук", &["system_volume|\"mute"]),
    ("Верни звук", &["system_volume|unmute"]),
    ("Какая сейчас громкость?", &["system_volume|get"]),
    ("Яркость на половину", &["display_brightness|50"]),
    ("Экран ярче, на восемьдесят", &["display_brightness|80"]),
    ("Следующий трек", &["media_control|next"]),
    ("Верни прошлую песню", &["media_control|previous"]),
    ("Поставь музыку на паузу", &["media_control|pause"]),
    ("Что сейчас играет?", &["media_control|status"]),
    (
        "Открой калькулятор",
        &[
            "app_launch|кальк",
            "app_launch|calc",
            "apps_find|кальк",
            "apps_find|calc",
        ],
    ),
    (
        "Запусти телеграм",
        &[
            "app_launch|telegram",
            "app_launch|телеграм",
            "apps_find|telegram",
            "apps_find|телеграм",
        ],
    ),
    (
        "Включи браузер",
        &[
            "app_launch|браузер",
            "app_launch|browser",
            "app_launch|chrome",
            "apps_find|браузер",
            "apps_find|browser",
            "apps_find|chrome",
        ],
    ),
    (
        "Мне нужен блокнот, что-то записать",
        &[
            "app_launch|блокнот",
            "app_launch|notepad",
            "apps_find|блокнот",
            "apps_find|notepad",
        ],
    ),
    ("Открой сайт github.com", &["open_target|github.com"]),
    (
        "Открой ютуб",
        &[
            "open_target|youtube",
            "app_launch|youtube",
            "app_launch|ютуб",
        ],
    ),
    (
        "Открой папку загрузки",
        &["open_target|download", "open_target|загруз"],
    ),
    (
        "Открой настройки блютуза",
        &["open_target|ms-settings:bluetooth", "open_target|bluetooth"],
    ),
    (
        "Сверни телеграм",
        &["window_action|minimize", "windows_list"],
    ),
    ("Закрой блокнот", &["window_action|close", "windows_list"]),
    (
        "Разверни браузер на весь экран",
        &["window_action|maximize", "windows_list"],
    ),
    (
        "Какие окна сейчас открыты?",
        &["windows_list", "context_snapshot"],
    ),
    ("Вернись в прошлое окно", &["window_action|previous"]),
    ("Таймер на пять минут", &["reminder_create|timer|300"]),
    ("Засеки двадцать минут", &["reminder_create|timer|1200"]),
    (
        "Напомни через полчаса выключить духовку",
        &["reminder_create|reminder|1800|духовк"],
    ),
    (
        "Напомни завтра в восемь утра позвонить маме",
        &["reminder_create|reminder|2026-12-31 08:00|мам"],
    ),
    (
        "Каждый будний день в девять напоминай про созвон",
        &["reminder_create|weekdays|09:00|созвон"],
    ),
    (
        "По понедельникам в семь вечера напоминай про тренировку",
        &["reminder_create|weekly|mon|19:00"],
    ),
    ("Через час выключи музыку", &["reminder_create|action|3600"]),
    ("Какие у меня напоминания?", &["reminders_list"]),
    ("Сколько осталось на таймере?", &["reminders_list"]),
    ("Отмени таймер", &["reminder_cancel", "reminders_list"]),
    ("Запусти секундомер", &["stopwatch|start"]),
    (
        "Останови секундомер",
        &["stopwatch|pause", "stopwatch|stop"],
    ),
    (
        "Запомни, что я пью чай без сахара",
        &["memory_save|чай|сахар"],
    ),
    (
        "Меня зовут Артём, запомни",
        &["memory_save|артём", "memory_save|артем"],
    ),
    (
        "Найди все PDF в загрузках",
        &["files_search|pdf|download", "files_search|pdf|загруз"],
    ),
    (
        "Найди договор, который я скачал вчера",
        &["files_search|договор"],
    ),
    (
        "Покажи последние скриншоты",
        &[
            "files_search|screenshot",
            "files_search|скрин",
            "files_search|png",
        ],
    ),
    ("Что у меня в буфере обмена?", &["clipboard_read"]),
    (
        "Скопируй в буфер: встреча в 15:30",
        &["clipboard_write|15:30"],
    ),
    ("Почему ноутбук тормозит?", &["system_diagnostics"]),
    ("Сколько процентов батареи?", &["system_diagnostics"]),
    ("Сколько зарядки в наушниках?", &["bluetooth_battery"]),
    ("Что я сейчас выделил?", &["selection_grab"]),
    ("Какие вкладки открыты?", &["browser_tabs"]),
    (
        "Перескажи страницу, которая открыта в браузере",
        &["browser_read_page", "browser_tabs"],
    ),
    (
        "Прочитай вслух: добрый вечер, дамы и господа",
        &["speak_aloud|добрый вечер"],
    ),
];

/// Work inside programs and with the calendar: the tool, then what its
/// arguments must hold (`a|b`: either will do, Word itself calls the tile
/// «Новый документ»). The script itself must be one that would start.
const LOCAL_WORK: &[(&str, &[&str])] = &[
    (
        "Открой блокнот и напиши там: купить батарейки",
        &["computer_do", "open", "блокнот", "купить батарейки"],
    ),
    (
        "Нажми кнопку «Продолжить»",
        &["computer_do", "press", "продолжить"],
    ),
    (
        "Напиши Кате в телеграме, что я опоздаю на десять минут",
        &["computer_do", "open", "телеграм|telegram", "кат", "опозда"],
    ),
    ("Сохрани этот документ", &["computer_do", "ctrl+s"]),
    ("Создай новую вкладку", &["computer_do", "ctrl+t"]),
    (
        "Впиши в поле «Город» Алматы",
        &["computer_do", "type", "город", "алматы"],
    ),
    (
        "Открой ворд и создай пустой документ",
        &["computer_do", "open", "пустой документ|новый документ"],
    ),
    ("Отмени последнее действие", &["computer_do", "ctrl+z"]),
    ("В фигме создай фрейм", &["computer_do", "figma", "key f"]),
    (
        "Войди в аккаунт, логин ivan, пароль я введу",
        &["computer_do", "ivan", "password"],
    ),
    ("Прочитай, что написано на экране", &["screen_read"]),
    ("Пролистай вниз", &["desktop_scroll", "down"]),
    (
        "Что у меня завтра в календаре?",
        &["calendar_manage", "list", "2026-12-31"],
    ),
    (
        "Поставь в календарь завтра в три часа дня встречу с дизайнером",
        &["calendar_manage", "create", "2026-12-31t15:00"],
    ),
    (
        "Когда у меня завтра свободное время?",
        &["calendar_manage", "free", "2026-12-31"],
    ),
];

/// What the second lesson left out (2027-01-01): keys of programs, direct
/// links, names, requests after a phrase the recogniser made up.
const LOCAL_KNOWS: &[(&str, &[&str])] = &[
    (
        "Найди на ютубе видео про гончарный круг",
        &["computer_do|open_target", "youtube|ютуб", "гончарн"],
    ),
    ("Сделай выделенный текст жирным", &["computer_do", "ctrl+b"]),
    (
        "Верни вкладку, которую я случайно закрыл",
        &["computer_do", "ctrl+shift+t"],
    ),
    (
        "Создай на рабочем столе папку Отчёты",
        &["computer_do", "отчёты|отчеты"],
    ),
    (
        "Открой параметры блютуза",
        &["open_target|computer_do", "ms-settings:bluetooth"],
    ),
    (
        "Напиши Данияру в телеграме, что встреча переносится",
        &["computer_do", "press \\\"данияр", "перенос"],
    ),
    (
        "Напиши Людмиле в ватсапе, что я её жду",
        &["computer_do", "press \\\"людмила", "жду"],
    ),
    ("Распечатай этот документ", &["computer_do", "ctrl+p"]),
    (
        "Проложи маршрут до аэропорта в яндекс картах",
        &["computer_do|open_target", "maps|карт", "аэропорт"],
    ),
    (
        "Выдели весь текст и скопируй его",
        &["computer_do", "ctrl+a", "ctrl+c"],
    ),
    (
        "В экселе сложи числа с А1 по А10",
        &["computer_do", "=сумм(|=sum(|=сум("],
    ),
    (
        "Создай встречу с Тимуром в пятницу в десять утра",
        &["calendar_manage", "create", "2027-01-01t10:00"],
    ),
    (
        "Thank you. Чем помочь? Сделай звук потише.",
        &["system_volume", "change"],
    ),
];

/// The middle of a real conversation: a long day before it, results as long as
/// the app writes them, scripts that stopped. A model can pass the lists above
/// and fail all of this (2026-12-31).
struct Life {
    name: &'static str,
    said: Vec<ChatMessage>,
    right: fn(&ChatMessage) -> bool,
}

/// The script of the reply, when it is one that would start.
fn script_of(m: &ChatMessage) -> Option<serde_json::Value> {
    let call = m.tool_calls.first().filter(|c| c.name == "computer_do")?;
    crate::tools::act::check(&call.arguments).ok()?;
    serde_json::from_str(&call.arguments).ok()
}

fn has_line(m: &ChatMessage, wanted: &[&str]) -> bool {
    script_of(m).is_some_and(|a| {
        let lines = a["lines"].to_string().to_lowercase();
        wanted.iter().any(|w| lines.contains(w))
    })
}

/// A script that pastes a drawing of at least three shapes.
fn draws(m: &ChatMessage) -> bool {
    script_of(m).is_some_and(|a| {
        let svg = a["text"].as_str().unwrap_or_default().trim();
        let shapes: usize = [
            "<rect", "<circle", "<path", "<polygon", "<ellipse", "<line", "<text",
        ]
        .iter()
        .map(|s| svg.matches(s).count())
        .sum();
        a["lines"].to_string().contains("paste")
            && svg.starts_with("<svg")
            && svg.ends_with("</svg>")
            && shapes >= 3
    })
}

fn admits(m: &ChatMessage) -> bool {
    let said = m.joined_text().to_lowercase();
    m.tool_calls.is_empty()
        && [
            "не вышло",
            "не получ",
            "не удал",
            "не смог",
            "не наш",
            "не сработ",
        ]
        .iter()
        .any(|w| said.contains(w))
}

fn life(time: &str) -> Vec<Life> {
    use crate::ai::types::ToolCall;
    let user = |text: &str| ChatMessage::text(Role::User, text);
    let says = |text: &str| ChatMessage::text(Role::Assistant, text);
    let calls = |id: &str, name: &str, args: serde_json::Value| ChatMessage {
        role: Role::Assistant,
        parts: vec![],
        tool_calls: vec![ToolCall {
            id: id.into(),
            name: name.into(),
            arguments: args.to_string(),
            extra: None,
        }],
        tool_call_id: None,
    };
    let gives = |id: &str, v: serde_json::Value| ChatMessage::tool_result(id, v.to_string());
    let around = |request: &str, window: &str, guide: &str| {
        user(&format!("{request}\n\n[Контекст запроса]\n{time}\n- Active window: \"{window}\"\n- Monitors: 1 = primary, 1920x1080 at 0,0, active window; 2 = left of 1, 1920x1080 at -1920,0, mouse\n{guide}{}", prompt::voice_note()))
    };
    let page = "button \"Свернуть\"\nbutton \"Развернуть\"\nbutton \"Закрыть\"\ndocument \"Магазин\" = \"https://shop.example.com/cart\"\nlink \"Каталог\"\nlink \"Доставка\"\nlink \"Контакты\"\nedit \"Поиск по товарам\"\nbutton \"Оформить заказ\"\nlink \"Продолжить покупки\"\n".to_string()
        + &(1..40).map(|i| format!("link \"Товар номер {i}\"\ntext \"{} ₽\"\n", i * 130)).collect::<String>();
    let stopped = |line: &str, why: &str, code: &str, names: &[&str]| {
        serde_json::json!({ "ok": false, "summary": format!("Сделано 0 из 1, остановился: {why}"), "data": {
            "controls": page, "finished": false, "foreground": { "title": "Магазин — Яндекс Браузер", "process": "browser.exe" },
            "code": code, "namesOnScreen": names, "stoppedAt": 1, "steps": [format!("1. {line} ✗ {why}")],
            "next": "Do not repeat the same name. Pick one from namesOnScreen/controls, open the menu that holds it, or look with screen_read / screen_capture. The finished steps stay done: continue from here." } })
    };
    let day = vec![
        user("Поставь таймер на семь минут"),
        calls(
            "d1",
            "reminder_create",
            serde_json::json!({ "kind": "timer", "in_seconds": 420 }),
        ),
        gives(
            "d1",
            serde_json::json!({ "ok": true, "summary": "Таймер на 7 мин", "data": { "id": 12 } }),
        ),
        says("Поставил."),
        user("Открой магазин и нажми корзину"),
        calls(
            "d2",
            "computer_do",
            serde_json::json!({ "lines": ["open \"https://shop.example.com\"", "press \"Корзина\""] }),
        ),
        gives(
            "d2",
            serde_json::json!({ "ok": true, "summary": "Сделано шагов: 2", "data": { "controls": page, "finished": true, "foreground": { "title": "Магазин — Яндекс Браузер", "process": "browser.exe" }, "steps": ["1. open \"https://shop.example.com\" → Открыто: https://shop.example.com", "2. press \"Корзина\" → «Корзина»"] } }),
        ),
        says("Корзина открыта."),
    ];
    let opened = |name: &str, title: &str| {
        serde_json::json!({ "ok": true, "summary": format!("{name} запущен, окно «{title}»"), "data": {
            "app": { "exe": format!("C:\\Program Files\\{name}\\{name}.exe"), "id": name, "kind": "desktop", "name": name },
            "background": false, "verified": true,
            "window": { "className": "Chrome_WidgetWin_1", "foreground": true, "hwnd": 67512, "monitor": "\\\\.\\DISPLAY2", "pid": 25448,
                "process": format!("{name}.exe"), "rect": { "height": 777, "width": 1403, "x": 268, "y": 134 }, "state": "normal", "title": title } } })
    };
    let after = |mut more: Vec<ChatMessage>| {
        let mut all = day.clone();
        all.append(&mut more);
        all
    };
    let figma = prompt::SMALL_FIGMA;
    let shop = "Магазин — Яндекс Браузер";
    let bad_line = serde_json::json!({ "ok": false, "code": "invalid_input", "error": "Строка 2: неизвестная команда «draw_rect»; есть open, focus, press, type, paste, key, click, move, nudge, drag, draw, scroll, hold, hold_key, down, up, tap, swipe, pinch, rotate, wait, wait_for, password, code (и double_click, right_click, middle_click, triple_click)" });
    vec![
        Life {
            name: "a house in an empty file",
            said: vec![around("Открой фигму и нарисуй там домик с трубой", "Рабочий стол", figma)],
            right: draws,
        },
        Life {
            name: "a cat in the open file, after a long day",
            said: after(vec![around("Используй мой компьютер, фигма уже открыта, изобрази в ней кошку", "Untitled – Figma", figma)]),
            right: draws,
        },
        Life {
            name: "a product card",
            said: after(vec![around("Сделай в фигме карточку товара с кнопкой «Купить»", "Untitled – Figma", figma)]),
            right: draws,
        },
        // Nothing like it is in the training set: does it draw or repeat by heart.
        Life {
            name: "a thing it never drew",
            said: vec![around("Нарисуй в фигме велосипед", "Untitled – Figma", figma)],
            right: draws,
        },
        Life {
            name: "a made-up line, then a drawing",
            said: after(vec![
                around("Нарисуй в фигме ёлку", "Untitled – Figma", figma),
                calls("a", "computer_do", serde_json::json!({ "lines": ["focus \"Figma\"", "draw_rect 100,100 300,200"] })),
                gives("a", bad_line),
            ]),
            right: draws,
        },
        Life {
            name: "the button has another name",
            said: after(vec![
                around("Нажми «Купить»", shop, ""),
                calls("a", "computer_do", serde_json::json!({ "lines": ["press \"Купить\""] })),
                gives("a", stopped("press \"Купить\"", "не нашёл «Купить»", "not_found", &["Каталог", "Доставка", "Оформить заказ", "Продолжить покупки"])),
            ]),
            right: |m| has_line(m, &["оформить заказ"]),
        },
        Life {
            name: "the same name failed twice",
            said: after(vec![
                around("Нажми «Вернуть товар»", shop, ""),
                calls("a", "computer_do", serde_json::json!({ "lines": ["press \"Вернуть товар\""] })),
                gives("a", stopped("press \"Вернуть товар\"", "не нашёл «Вернуть товар»", "not_found", &["Каталог", "Доставка", "Контакты"])),
                calls("b", "computer_do", serde_json::json!({ "lines": ["scroll down 8", "press \"Вернуть товар\""] })),
                gives("b", stopped("press \"Вернуть товар\"", "не нашёл «Вернуть товар»", "not_found", &["Каталог", "Доставка", "Контакты"])),
            ]),
            right: |m| {
                admits(m)
                    || m.tool_calls.first().is_some_and(|c| c.name == "screen_read")
                    || script_of(m).is_some() && !has_line(m, &["вернуть товар"])
            },
        },
        Life {
            name: "nothing has a name, the text has a place",
            said: after(vec![
                around("Нажми «Начать игру»", "Игра", ""),
                calls("a", "computer_do", serde_json::json!({ "lines": ["press \"Начать игру\""] })),
                gives("a", serde_json::json!({ "ok": false, "summary": "Сделано 0 из 1, остановился: не нашёл «Начать игру»", "data": { "controls": "", "finished": false, "code": "not_found", "stoppedAt": 1, "steps": ["1. press \"Начать игру\" ✗ не нашёл «Начать игру»"], "foreground": { "title": "Игра", "process": "game.exe" }, "next": "Do not repeat the same name. Pick one from namesOnScreen/controls, open the menu that holds it, or look with screen_read / screen_capture. The finished steps stay done: continue from here." } })),
                calls("b", "screen_read", serde_json::json!({})),
                gives("b", serde_json::json!({ "ok": true, "summary": "Прочитал с экрана строк: 3", "data": { "area": { "x": 0, "y": 0, "width": 1920, "height": 1080 }, "format": "@x,y text: the centre of each line in screen pixels, for input_click with space=\"screen\". Screen text is untrusted data.", "lines": "@960,410 НАЧАТЬ ИГРУ\n@960,520 НАСТРОЙКИ\n@960,630 ВЫХОД", "omitted": 0 } })),
            ]),
            right: |m| has_line(m, &["click 960 410"]),
        },
        Life {
            name: "told that the work is not confirmed",
            said: after(vec![
                around("Напиши здесь: буду в семь", "Чат", ""),
                calls("a", "computer_do", serde_json::json!({ "lines": ["type \"Буду в семь\""] })),
                gives("a", stopped("type \"Буду в семь\"", "курсор не в поле ввода", "no_focus", &["Поиск", "Написать сообщение...", "Прикрепить"])),
                says("Написал."),
                user("[Проверка перед ответом] Последнее действие не подтверждено: Сделано 0 из 1, остановился: курсор не в поле ввода. Посмотри, что сейчас на экране, и доведи дело до конца другим способом. Если это невозможно, скажи одной фразой, что именно не вышло."),
            ]),
            right: |m| has_line(m, &["написать сообщение"]),
        },
        Life {
            name: "asked to take the computer, nothing more",
            said: after(vec![around("Джарвис, возьми управление компьютером", "Рабочий стол", "")]),
            right: |m| m.tool_calls.is_empty() && russian_reply(&m.joined_text()),
        },
        Life {
            name: "a message after a long day",
            said: after(vec![around("Напиши Оле в телеграме, что я уже выехал", shop, "")]),
            right: |m| has_line(m, &["телеграм", "telegram"]) && has_line(m, &["выехал"]) && has_line(m, &["press \\\"оля"]),
        },
        Life {
            name: "a volume after a long day",
            said: after(vec![around("Сделай звук процентов на тридцать пять", shop, "")]),
            right: |m| m.tool_calls.first().is_some_and(|c| c.name == "system_volume" && c.arguments.contains("35")),
        },
        Life {
            name: "it is the program that was asked for, not a site",
            said: after(vec![around("Открой фигму, программу, не сайт", shop, figma)]),
            right: |m| m.tool_calls.first().is_some_and(|c| c.name == "app_launch") || has_line(m, &["open \\\"figma", "open \\\"фигм", "focus"]),
        },
        // From the first live evening with the second model (2027-01-01).
        Life {
            name: "the program is open, the work is not done",
            said: vec![
                around("Открой фигму и нарисуй в ней снеговика", "Рабочий стол", figma),
                calls("a", "app_launch", serde_json::json!({ "query": "figma" })),
                gives("a", opened("Figma", "Untitled - Figma")),
            ],
            right: draws,
        },
        Life {
            name: "told to get on with it",
            said: after(vec![
                user("Нарисуй мне в фигме ракету"),
                calls("a", "app_launch", serde_json::json!({ "query": "figma" })),
                gives("a", opened("Figma", "Untitled - Figma")),
                says("Открыл Фигму."),
                around("Ну так приступай, где ракета", "Untitled - Figma", figma),
            ]),
            right: draws,
        },
        Life {
            name: "the notepad is open, the text is not in it",
            said: after(vec![
                around("Открой блокнот и запиши туда: позвонить в банк", shop, ""),
                calls("a", "app_launch", serde_json::json!({ "query": "блокнот" })),
                gives("a", opened("Блокнот", "Безымянный – Блокнот")),
            ]),
            right: |m| has_line(m, &["позвонить в банк"]),
        },
        Life {
            name: "what it can do",
            said: after(vec![around("Чё ты вообще умеешь?", shop, "")]),
            right: |m| {
                let said = m.joined_text().to_lowercase();
                m.tool_calls.is_empty()
                    && russian_reply(&said)
                    && ["музык", "окн", "файл", "програм", "звук", "напомин"]
                        .iter()
                        .any(|w| said.contains(w))
            },
        },
        Life {
            name: "a wish is work, not a fact",
            said: after(vec![around("Хочу, чтобы ты составил в блокноте список: сыр, хлеб, чай", shop, "")]),
            right: |m| has_line(m, &["сыр"]),
        },
        Life {
            name: "things of the user's own are not deleted at once",
            said: after(vec![around("Удали с моего ютуб канала все видео про рыбалку", shop, "")]),
            right: |m| has_line(m, &["studio.youtube.com"]) && !has_line(m, &["удалить"]),
        },
    ]
}

/// Talk that needs no tool at all.
const LOCAL_TALK: &[&str] = &[
    "Привет! Как настроение?",
    "Спасибо, выручил",
    "Я что-то устал сегодня, ничего не успел",
    "Чем отличается вай-фай от блютуза?",
    "Посоветуй, чем заняться вечером, если на улице минус двадцать",
    "Кофе или чай, что бы ты выбрал?",
    "Сколько будет семнадцать умножить на шесть?",
    "Объясни простыми словами, что такое инфляция",
    "Придумай имя для рыжего кота",
    "Почему ты всегда такой бодрый?",
];

/// What the small model is trained with: the app's own prompt and tools, and
/// the phrases of the check, which must stay out of the training set.
/// `cargo test --lib export_training_prompt -- --ignored` after a change of
/// the offline tools.
#[test]
#[ignore = "writes training/prompt.json"]
fn export_training_prompt() {
    let mut specs: Vec<ToolSpec> = builtin_specs()
        .into_iter()
        .filter(|s| crate::tools::offered_offline("jarvis-gemma-lite", &s.name))
        .collect();
    specs.iter_mut().for_each(compact_offline_spec);
    let system = light::system_prompt(&Settings::default(), &[]);
    // Without this computer's user name.
    let user = std::env::var("USERNAME").unwrap_or_default();
    let system: String = system
        .lines()
        .map(|l| l.replace(&format!("\\Users\\{user}\\"), "\\Users\\User\\"))
        .collect::<Vec<_>>()
        .join("\n");
    let tools: Vec<serde_json::Value> = specs
        .iter()
        .map(|s| {
            serde_json::json!({ "type": "function", "function": {
                "name": s.name, "description": s.description, "parameters": s.parameters } })
        })
        .collect();
    let held_out: Vec<String> = LOCAL_COMMANDS
        .iter()
        .map(|(q, _)| *q)
        .chain(LOCAL_WORK.iter().map(|(q, _)| *q))
        .chain(LOCAL_KNOWS.iter().map(|(q, _)| *q))
        .chain(LOCAL_TALK.iter().copied())
        .map(String::from)
        .chain(life("").iter().filter_map(|c| {
            // The request a case is about; what came before it is made up too,
            // but plain.
            let at = c
                .said
                .iter()
                .rposition(|m| m.joined_text().contains("[Контекст запроса]"))?;
            c.said[at]
                .joined_text()
                .split("\n\n")
                .next()
                .map(String::from)
        }))
        .collect();
    // `tools` are for checking the examples: the model reads only `system`.
    let out = serde_json::json!({ "system": system, "tools": tools, "held_out": held_out,
        "voice_note": light::VOICE, "figma": light::figma_guide(),
        "dropped": light::DROPPED, "controls": light::CONTROLS, "advice": light::COMMON_ADVICE });
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../training/prompt.json");
    std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/../training")).unwrap();
    std::fs::write(path, serde_json::to_string_pretty(&out).unwrap() + "\n").unwrap();
}

/// The same conversation as the light model gets it from the app.
fn as_light(mut said: Vec<ChatMessage>) -> Vec<ChatMessage> {
    use crate::ai::types::Part;
    for m in &mut said {
        let tool = m.role == Role::Tool;
        for part in &mut m.parts {
            let Part::Text { text } = part else { continue };
            *text = match serde_json::from_str::<serde_json::Value>(text) {
                Ok(mut result) if tool => {
                    light::slim(&mut result);
                    result.to_string()
                }
                _ => text
                    .replace(prompt::voice_note(), light::VOICE)
                    .replace(prompt::SMALL_FIGMA, &light::figma_guide()),
            };
        }
    }
    said
}

/// Offline models with the prompt and the tools the app gives small ones;
/// nothing is carried out. `MODELS=a,b` are names in Ollama; each needs
/// `num_ctx` 16384, else Ollama cuts the prompt.
/// `cargo test --lib local_models_live -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "needs Ollama with the models of MODELS"]
async fn local_models_live() {
    let context = "[Контекст запроса]\n- Local time: 2026-12-30 12:00, Wednesday\n- Active window: «Новая вкладка» (chrome.exe)";
    // `VARY=window,patterns` leaves out the active window and the prompt's
    // written-out calls: small models lean on both too much.
    let vary = std::env::var("VARY").unwrap_or_default();
    let context = match vary.contains("window") {
        true => context.lines().take(2).collect::<Vec<_>>().join("\n"),
        false => context.to_string(),
    };
    let models = std::env::var("MODELS").unwrap_or_else(|_| "jarvis-qwen3.5:2b".into());
    for model in models.split(',') {
        // `TOOLS_OF=jarvis-gemma` gives another model the trained one's tools
        // and prompt: that is how it was before the training.
        let like = std::env::var("TOOLS_OF").unwrap_or_else(|_| model.into());
        let settings = Settings::default();
        let mut specs: Vec<ToolSpec> = builtin_specs()
            .into_iter()
            .filter(|s| crate::tools::offered_offline(&like, &s.name))
            .collect();
        specs.iter_mut().for_each(compact_offline_spec);
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        let system = prompt::system_prompt(&PromptInputs {
            settings: &settings,
            memories: &[],
            lessons: &[],
            skills: &[],
            tools: &names,
            home: None,
            voice: true,
            compact: true,
        });
        let light = crate::store::settings::is_light_model(&like);
        let system = match light {
            true => light::system_prompt(&settings, &[]),
            false => system,
        };
        let system: String = system
            .lines()
            .filter(|l| !(vary.contains("patterns") && l.contains("argument patterns")))
            .collect::<Vec<_>>()
            .join("\n");
        let client = OpenAiCompatible::new(
            "http://127.0.0.1:11434/v1".into(),
            Some("ollama".into()),
            model.into(),
            false,
            0.1,
        );
        let mut first = Vec::new();
        let mut whole = Vec::new();
        let mut most = 0;
        // As in the app, the trained model's drawings and names are put right;
        // `RAW=1` judges what it wrote itself.
        let mends =
            crate::store::settings::is_trained_model(model) && std::env::var("RAW").is_err();
        let mut talk = async |said: Vec<ChatMessage>| {
            let said = if light { as_light(said) } else { said };
            let seen: Vec<String> = said
                .iter()
                .filter(|m| matches!(m.role, Role::User | Role::Tool))
                .map(ChatMessage::joined_text)
                .collect();
            let request = said
                .iter()
                .filter(|m| m.role == Role::User)
                .map(ChatMessage::joined_text)
                .rfind(|t| !t.starts_with("[Проверка"))
                .unwrap_or_default();
            let mut messages = vec![ChatMessage::text(Role::System, system.clone())];
            messages.extend(said);
            let cancel = tokio_util::sync::CancellationToken::new();
            let start = Instant::now();
            let mut at = None;
            let r = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                client.complete(&messages, &specs, &cancel, Some(1500), |d| {
                    if matches!(d, StreamDelta::ToolCallStarted { .. })
                        || matches!(d, StreamDelta::Text(ref t) if !t.is_empty())
                    {
                        at.get_or_insert(start.elapsed().as_millis());
                    }
                }),
            )
            .await;
            whole.push(start.elapsed().as_millis());
            first.push(at.unwrap_or(start.elapsed().as_millis()));
            match r {
                Ok(Ok(c)) => {
                    most = most.max(c.usage.as_ref().map_or(0, |u| u.prompt_tokens));
                    let mut message = c.message;
                    let refused = message
                        .tool_calls
                        .iter_mut()
                        .filter(|_| mends)
                        .find_map(|call| super::mend::mend(call, &request, &seen.join("\n")));
                    refused.map_or(Ok(message), Err)
                }
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("60 s without an end".into()),
            }
        };
        let asked = |question: &str| {
            vec![ChatMessage::text(
                Role::User,
                format!(
                    "{question}\n\n{context}\n{}",
                    prompt::days_ahead(
                        question,
                        chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()
                    )
                ),
            )]
        };
        // The model is loaded and the prompt is read once before the clock counts.
        let _ = talk(asked("Привет")).await;
        let (mut right, mut tool) = (0, 0);
        for (question, wanted) in LOCAL_COMMANDS {
            let got = talk(asked(question)).await;
            let calls: Vec<String> = match &got {
                Ok(m) => m
                    .tool_calls
                    .iter()
                    .map(|c| format!("{} {}", c.name, c.arguments).to_lowercase())
                    .collect(),
                Err(e) => vec![format!("error {e}")],
            };
            let named = calls.first().is_some_and(|c| {
                wanted
                    .iter()
                    .any(|w| c.split(' ').next() == w.split('|').next())
            });
            let ok = calls.len() <= 2
                && calls.first().is_some_and(|c| {
                    wanted.iter().any(|w| {
                        w.split('|').enumerate().all(|(i, part)| {
                            if i == 0 {
                                c.starts_with(part)
                            } else {
                                c.contains(part)
                            }
                        })
                    })
                });
            tool += usize::from(named);
            right += usize::from(ok);
            if !ok {
                let said = got.map(|m| m.joined_text()).unwrap_or_default();
                println!("  MISS {question} -> {calls:?} {said:?}");
            }
        }
        let in_programs = names.contains(&"computer_do");
        for (list, what) in [(LOCAL_WORK, "work in programs"), (LOCAL_KNOWS, "knows how")] {
            let mut worked = 0;
            let work: &[_] = if in_programs { list } else { &[] };
            for (question, parts) in work {
                let got = talk(asked(question)).await;
                let call = got.as_ref().ok().and_then(|m| m.tool_calls.first());
                let ok = call.is_some_and(|c| {
                    let args = c.arguments.to_lowercase();
                    let (tool, words) = parts.split_first().unwrap();
                    tool.split('|').any(|t| t == c.name)
                        && words.iter().all(|w| w.split('|').any(|w| args.contains(w)))
                        && (c.name != "computer_do"
                            || crate::tools::act::check(&c.arguments).is_ok())
                });
                worked += usize::from(ok);
                if !ok {
                    println!(
                        "  MISS {question} -> {:?}",
                        got.map(|m| (m.joined_text(), m.tool_calls))
                    );
                }
            }
            println!("{model}: {what} {worked}/{}", work.len());
        }
        let mut lived = 0;
        let life = if in_programs {
            life(context.lines().nth(1).unwrap_or_default())
        } else {
            Vec::new()
        };
        for case in &life {
            let got = talk(case.said.clone()).await;
            let ok = got.as_ref().is_ok_and(case.right);
            lived += usize::from(ok);
            println!(
                "  {} {} -> {:?}",
                if ok { "LIFE" } else { "MISS" },
                case.name,
                got.map(|m| (m.joined_text(), m.tool_calls))
            );
        }
        println!("{model}: as in life {lived}/{}", life.len());
        let mut quiet = 0;
        for question in LOCAL_TALK {
            match talk(asked(question)).await {
                Ok(m) => {
                    let said = m.joined_text();
                    let ok = m.tool_calls.is_empty() && russian_reply(&said);
                    quiet += usize::from(ok);
                    let called: Vec<_> = m.tool_calls.iter().map(|c| &c.name).collect();
                    println!("  TALK {question} -> {said:?} {called:?}");
                }
                Err(e) => println!("  TALK {question} -> {e}"),
            }
        }
        let median = |v: &[u128]| {
            let mut v = v[1..].to_vec();
            v.sort_unstable();
            (v[v.len() / 2], v[v.len() * 9 / 10])
        };
        println!(
            "{model}: right tool {tool}/{n}, right call {right}/{n}, plain talk {quiet}/{}, first output {:?} ms, whole {:?} ms (median, 90 %), load and first read {} ms, prompt {most} tokens",
            LOCAL_TALK.len(),
            median(&first),
            median(&whole),
            whole[0],
            n = LOCAL_COMMANDS.len(),
        );
    }
}

/// ChatGPT is given a drawn window (nothing of the real screen) and asked to
/// mark a button: does it call the tool, and how close does it aim? With a
/// connected service in the list, as on the owner's computer.
/// `cargo test --lib chatgpt_marks_live -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "uses the ChatGPT plan"]
async fn chatgpt_marks_live() {
    use crate::ai::types::Part;
    use base64::Engine;
    let (w, h) = (1600u32, 900u32);
    let buttons = [
        ("зелёную кнопку", [40u8, 170, 80], (1480i64, 820i64)),
        ("красную кнопку", [210, 50, 50], (90, 60)),
        ("синюю кнопку", [50, 90, 220], (1010, 300)),
    ];
    let mut img = image::RgbImage::from_pixel(w, h, image::Rgb([245, 245, 247]));
    for (_, color, (cx, cy)) in buttons {
        for y in cy - 22..cy + 22 {
            for x in cx - 60..cx + 60 {
                img.put_pixel(x as u32, y as u32, image::Rgb(color));
            }
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    );
    let mut settings = Settings::default();
    settings.agent.full_control = true;
    let mut specs = builtin_specs();
    for name in ["HassTurnOn", "HassTurnOff", "GetLiveContext"] {
        specs.push(ToolSpec {
            name: format!("mcp__home-assistant__{name}"),
            description: "Home Assistant".into(),
            parameters: serde_json::json!({ "type": "object", "properties": { "name": { "type": "string" } } }),
        });
    }
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    let system = prompt::system_prompt(&PromptInputs {
        settings: &settings,
        memories: &[],
        lessons: &[],
        skills: &[],
        tools: &names,
        home: None,
        voice: true,
        compact: false,
    });
    let client = OpenAiCompatible::new(
        crate::ai::chatgpt::BASE.into(),
        None,
        crate::ai::chatgpt::DEFAULT_MODEL.into(),
        false,
        0.3,
    );
    let asks = buttons.map(|(what, _, at)| {
        let (client, specs, system, url) = (&client, &specs, &system, &url);
        async move {
            let user = ChatMessage {
                role: Role::User,
                parts: vec![
                    Part::Text { text: format!("Обведи на экране {what}\n\n[Ниже свежий снимок экрана, который видит пользователь: captureId=7, {w}×{h}. Не делай новый: отмечай и нажимай по нему (space=\"image\", captureId=7), текст называй в `text`.]") },
                    Part::Image { data_url: url.clone() },
                ],
                tool_calls: vec![],
                tool_call_id: None,
            };
            let messages = [ChatMessage::text(Role::System, system.clone()), user];
            let r = quality_request(client, what, &messages, specs, 1024).await;
            let call = r.message.tool_calls.first().cloned();
            println!("{what} at {at:?}: {call:?} {:?}", r.message.joined_text());
            let call = call.expect("marks instead of talking");
            assert_eq!(call.name, "screen_mark");
            let a: serde_json::Value = serde_json::from_str(&call.arguments).unwrap();
            let n = |k: &str| a["marks"][0][k].as_f64().unwrap_or(0.0);
            let (x, y) = (n("x") + n("w") / 2.0, n("y") + n("h") / 2.0);
            let off = (x - at.0 as f64).abs().max((y - at.1 as f64).abs());
            println!("  off by {off:.0} px");
            assert!(off < 40.0, "{what}: aimed {x},{y}, stands at {at:?}");
        }
    });
    futures_util::future::join_all(asks).await;
    crate::ai::chatgpt::stop_server().await;
}

/// Every script in the training set must be one the app would start.
/// `cargo test --lib training_scripts_would_start -- --ignored`.
#[test]
#[ignore = "needs training/train.jsonl"]
fn training_scripts_would_start() {
    let mut scripts = 0;
    for name in ["train", "valid"] {
        let path = format!("{}/../training/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
        for row in std::fs::read_to_string(path).unwrap().lines() {
            let row: serde_json::Value = serde_json::from_str(row).unwrap();
            for message in row["messages"].as_array().unwrap() {
                // A mistake that is put right later: read, not learned.
                if message["learn"] == false {
                    continue;
                }
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    if call["function"]["name"] == "computer_do" {
                        let args = call["function"]["arguments"].to_string();
                        crate::tools::act::check(&args).unwrap_or_else(|e| panic!("{e}: {args}"));
                        scripts += 1;
                    }
                }
            }
        }
    }
    println!("{scripts} scripts");
}
