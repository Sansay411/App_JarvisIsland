// Questions to the assistant: Workers AI, streamed into the same message.
import { Buffer } from "node:buffer";
import { systemPrompt } from "./knowledge";
import type { Turn } from "./store";
import type { Lang } from "./ui";

export const MODEL = "@cf/google/gemma-4-26b-a4b-it";
export const EARS = "@cf/openai/whisper-large-v3-turbo";
const MEMORY = 4;

/** The one thing the bot needs from the AI binding. */
export interface Ai {
  run(model: string, input: Record<string, unknown>): Promise<unknown>;
}

/** Text of one server-sent event, whichever of the two shapes the model speaks. */
export function delta(line: string): string {
  if (!line.startsWith("data:")) return "";
  const body = line.slice(5).trim();
  if (!body || body === "[DONE]") return "";
  try {
    const e = JSON.parse(body) as { response?: unknown; choices?: { delta?: { content?: unknown } }[] };
    const text = e.choices?.[0]?.delta?.content ?? e.response;
    return typeof text === "string" ? text : "";
  } catch {
    return "";
  }
}

export async function* streamText(stream: ReadableStream<Uint8Array>): AsyncGenerator<string> {
  const decoder = new TextDecoder();
  let rest = "";
  for await (const chunk of stream as unknown as AsyncIterable<Uint8Array>) {
    rest += decoder.decode(chunk, { stream: true });
    const lines = rest.split("\n");
    rest = lines.pop() ?? "";
    for (const line of lines) {
      const text = delta(line);
      if (text) yield text;
    }
  }
  const tail = delta(rest);
  if (tail) yield tail;
}

export async function askModel(
  ai: Ai,
  o: { question: string; talk: Turn[]; lang: Lang; version: string },
): Promise<AsyncGenerator<string>> {
  const messages = [
    { role: "system", content: systemPrompt(o.lang, o.version) },
    ...o.talk.slice(-MEMORY).flatMap((t) => [
      { role: "user", content: t.q },
      { role: "assistant", content: t.a },
    ]),
    { role: "user", content: o.question },
  ];
  const stream = await ai.run(MODEL, {
    messages,
    stream: true,
    max_tokens: 700,
    temperature: 0.3,
    chat_template_kwargs: { enable_thinking: false },
  });
  return streamText(stream as ReadableStream<Uint8Array>);
}

export async function hear(ai: Ai, audio: ArrayBuffer): Promise<string> {
  const out = (await ai.run(EARS, { audio: Buffer.from(audio).toString("base64"), vad_filter: true })) as {
    text?: string;
  };
  return (out.text ?? "").trim();
}

export function remember(talk: Turn[], turn: Turn): string {
  return JSON.stringify([...talk, { q: turn.q.slice(0, 1000), a: turn.a.slice(0, 1500) }].slice(-MEMORY));
}

export function parseTalk(raw: string): Turn[] {
  try {
    return JSON.parse(raw) as Turn[];
  } catch {
    return [];
  }
}
