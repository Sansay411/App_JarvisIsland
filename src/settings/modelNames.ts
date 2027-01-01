// How providers and models are called on their blocks: a name a person knows and
// a few words on what it is for. An id nobody has described yet is shown as is.

/** Names of the presets without the explanations their labels carry. */
const PRESETS: Record<string, { name: string; about: string }> = {
  auto: { name: "Авто", about: "Gemini с ключом, иначе Jarvis Cloud" },
  "jarvis-cloud": { name: "Jarvis Cloud", about: "По подписке, без настройки" },
  chatgpt: { name: "ChatGPT", about: "Своя подписка" },
  antigravity: { name: "Gemini", about: "Аккаунт Google" },
  anthropic: { name: "Claude", about: "Ключ Claude Console" },
  gemini: { name: "Gemini API", about: "Ключ AI Studio" },
  dashscope: { name: "Qwen", about: "Ключ Alibaba Cloud" },
  deepseek: { name: "DeepSeek", about: "Свой ключ" },
  openai: { name: "OpenAI API", about: "Свой ключ" },
  openrouter: { name: "OpenRouter", about: "Много моделей, один ключ" },
  ollama: { name: "Ollama", about: "Модели на этом компьютере" },
  lmstudio: { name: "LM Studio", about: "Модели на этом компьютере" },
  custom: { name: "Свой сервер", about: "Любой адрес с API OpenAI" },
};

export function presetCard(p: { id: string; label: string }): { name: string; about?: string } {
  return PRESETS[p.id] ?? { name: p.label };
}

const KNOWN: Record<string, string> = {
  "gemini-helium": "Быстрая и точная, лучше всех управляет компьютером",
  "gemini-3.1-flash-lite": "Проще и дешевле",
  "gemini-3.1-pro-preview": "Думает дольше, для трудных вопросов",
};

const FAMILY: [RegExp, string][] = [
  [/^claude.*opus/, "Самая умная"],
  [/^claude.*sonnet/, "Умная и дешевле Opus"],
  [/^claude.*haiku/, "Самая быстрая и дешёвая"],
  [/helium-low$/, "Самая быстрая, её хватает для управления компьютером"],
  [/helium-(medium|high)$/, "Думает дольше перед ответом"],
];

const WORD: Record<string, string> = { gpt: "GPT", api: "API" };

/** «claude-opus-5-6» is «Claude Opus 5.6», «gpt-6.3-astra» is «GPT-6.3 Astra». */
export function modelName(id: string): { name: string; about?: string } {
  const about = KNOWN[id] ?? FAMILY.find(([re]) => re.test(id))?.[1];
  if (!/^(claude|gemini|gpt)-/.test(id)) return { name: id, about };
  const name = id
    .replace(/-(\d)-(\d+)(?=-|$)/g, "-$1.$2")
    .split("-")
    .map((w) => WORD[w] ?? w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ")
    .replace(/^GPT /, "GPT-");
  return { name, about };
}
