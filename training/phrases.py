"""The requests of the training set in other people's words, by an open model
on a rented or free GPU (Gemma 4 26B, Apache 2.0; needs about 20 GB of video
memory, two T4 will do). Runs beside an Ollama server.

    python phrases.py --out /kaggle/working            # everything
    python phrases.py --out /kaggle/working --few 40   # a look at the quality

Reads requests.jsonl, writes phrases.jsonl, talks.jsonl and room.jsonl. Every
paraphrase is read once more by the model next to the action it must lead to;
the ones that lost or changed something are dropped. Goes on where it stopped.
"""

import argparse
import concurrent.futures as cf
import json
import random
import re
import time
import urllib.request
from pathlib import Path

URL = "http://127.0.0.1:11434/api/chat"


def ask(model, prompt, schema, temperature, room):
    body = {
        "model": model, "stream": False, "think": False, "format": schema, "keep_alive": "2h",
        "options": {"temperature": temperature, "top_p": 0.95, "num_ctx": 2048, "num_predict": room},
        "messages": [{"role": "user", "content": prompt}],
    }
    for attempt in range(3):
        try:
            req = urllib.request.Request(URL, json.dumps(body).encode(), {"Content-Type": "application/json"})
            with urllib.request.urlopen(req, timeout=600) as r:
                return json.loads(json.loads(r.read())["message"]["content"])
        except (OSError, ValueError, KeyError) as e:
            error = e
            time.sleep(2 * attempt + 1)
    print("skipped:", error, flush=True)
    return None


def listed(name, item, n):
    return {"type": "object", "properties": {name: {"type": "array", "items": item, "minItems": n, "maxItems": n}}, "required": [name]}


STRING = {"type": "string"}
SAY = """Люди говорят с голосовым помощником Джарвисом на компьютере. Вот просьба:

«{ask}»

Скажи то же самое пятью разными способами, как сказали бы вслух пять разных людей:
1) совсем коротко, как своему;
2) разговорно, с живыми словечками;
3) длинно и сбивчиво, с запинкой или поправкой на ходу;
4) не приказом, а через желание или нужду («мне бы…», «надо, чтобы…»);
5) наспех: без запятых, одно неважное слово пропущено, но все слова раздельно, через пробел.

Смысл и все подробности остаются прежними: числа, время, дни, имена, названия, программы.{keep} Ничего не добавляй от себя и ничего не теряй. Имя помощника не произноси. Только естественный русский язык, без кавычек вокруг фразы."""
CHECK = """Помощник на компьютере услышал просьбу и сделал вот что:
{does}

Исходная просьба: «{ask}»

Другие формулировки:
{said}

Проверь каждую по порядку, строго и независимо от остальных. Представь, что исходной просьбы ты не слышал, а слышал только эту фразу:
- does: что по ней сделает помощник, до восьми слов;
- same: true, только если это ровно то же действие с теми же числами, временем, днями, именами, программами и текстом, и ничего не пропало, не добавилось и не стало расплывчатым;
- natural: true, только если живой человек так сказал бы по-русски, без ошибок в падежах и выдуманных слов."""
VERDICT = {"type": "object", "properties": {"does": {"type": "string"}, "same": {"type": "boolean"}, "natural": {"type": "boolean"}}, "required": ["does", "same", "natural"]}


def phrase(model, row):
    keep = "" if not row["keep"] else " Дословно сохрани: " + "; ".join(f"«{k}»" for k in row["keep"]) + "."
    got = ask(model, SAY.format(ask=row["ask"], keep=keep), listed("said", STRING, 5), 0.9, 500)
    if not got:
        return None
    said = list(dict.fromkeys(re.sub(r'^\d[).]\s+|^[«"]|[»"]$', "", s).strip() for s in got["said"]))
    # Words run together are of no use: nobody hears speech like that.
    known = set(re.findall(r"\w+", row["ask"].lower()))
    said = [s for s in said if all(len(w) < 17 or w in known for w in re.findall(r"\w+", s.lower()))]
    n = len(said)
    if not n:
        return None
    ok = ask(model, CHECK.format(ask=row["ask"], does=row["does"], said="\n".join(f"{i + 1}) {s}" for i, s in enumerate(said))), listed("checked", VERDICT, n), 0, 600)
    if not ok:
        return None
    fine = [c["same"] and c["natural"] for c in ok["checked"]]
    return {**row, "said": [s for s, f in zip(said, fine) if f], "dropped": [s for s, f in zip(said, fine) if not f]}


def turn(text):
    return re.sub(r"^\s*(человек|джарвис|помощник|пользователь)\s*:\s*", "", text, flags=re.I).strip()


TOPICS = """усталость после работы|утро и кофе|плохая погода|домашние животные|еда и готовка|выбор фильма|книги|музыка|спорт и лень|сон|учёба и экзамены|работа и начальник|дедлайн|программирование|игры|космос|история|физика простыми словами|биология простыми словами|деньги и копилка|путешествия|город и пробки|друзья и ссоры|семья|день рождения|подарки|шутки|загадки|философский вопрос|кто ты такой, Джарвис|чувства помощника|комплимент помощнику|грубость помощнику|благодарность|прощание на ночь|приветствие|совет перед важной встречей|волнение перед выступлением|привычки|здоровье без диагнозов|ремонт дома|растения|машины|технологии|интернет простыми словами|математика в уме|русский язык и слова|перевод слова|придумать название|придумать тост|спор ни о чём|скука|воспоминания из детства|мечты|праздники|хорошая новость|плохая новость|поддержка после неудачи|выбор между двумя вещами|короткая история|интересный факт""".split("|")
MOODS = ["бодрое", "уставшее", "ироничное", "задумчивое", "торопливое", "весёлое", "раздражённое", "спокойное"]
TALK = """Напиши {n} коротких устных разговора человека с Джарвисом, помощником на его компьютере. Тема: {topic}. Настроение человека: {mood}.

Джарвис: умный, спокойный, верный, с тонким юмором по делу; говорит на «ты», как друг за соседним столом. Отвечает по существу, одним или двумя предложениями. Никаких «чем могу помочь», «как искусственный интеллект», списков, смайликов, цифр и иностранных букв: числа словами, названия по-русски. Факты только верные. Он не обещает сделать что-то на компьютере и не притворяется, что сделал.

Каждый разговор: {turns}. Реплики человека разные, живые, как в речи. Пиши только сами слова, без «Человек:» и «Джарвис:»."""
ROOM = """Микрофон помощника случайно слышит чужую речь в комнате. Напиши {n} разных обрывков такой речи по-русски, каждый одной фразой от трёх до пятнадцати слов. Источник: {source}. Никто не обращается к помощнику и ничего у него не просит."""
SOURCES = ["телефонный разговор", "разговор за ужином", "сериал", "новости по телевизору", "видео блогера", "спор супругов", "разговор с ребёнком", "созвон по работе", "подкаст", "песня", "футбольный комментатор", "соседи за стеной", "разговор в голосовом чате игры", "аудиокнига", "лекция"]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--model", default="gemma4:26b")
    p.add_argument("--out", default=".")
    p.add_argument("--few", type=int, default=0)
    p.add_argument("--hours", type=float, default=8, help="stop in time to save the result")
    p.add_argument("--jobs", type=int, default=8)
    a = p.parse_args()
    out, end = Path(a.out), time.time() + a.hours * 3600
    rows = [json.loads(line) for line in open(Path(__file__).parent / "requests.jsonl", encoding="utf-8")]
    done = out / "phrases.jsonl"
    ready = {json.loads(line)["ask"] for line in open(done, encoding="utf-8")} if done.exists() else set()
    rows = [r for r in rows if r["ask"] not in ready]
    random.Random(7).shuffle(rows)
    rows = rows[: a.few or None]

    def talk(job):
        topic, mood, pairs = job
        turns = 2 * pairs
        got = ask(a.model, TALK.format(n=4, topic=topic, mood=mood, turns="вопрос и ответ" if pairs == 1 else "вопрос, ответ, реплика человека в продолжение, ответ"),
                  listed("talks", {"type": "array", "items": STRING, "minItems": turns, "maxItems": turns}, 4), 0.95, 1200)
        return [{"turns": [turn(t) for t in x]} for x in got["talks"]] if got else []

    def room(source):
        got = ask(a.model, ROOM.format(n=20, source=source), listed("said", STRING, 20), 1.0, 1000)
        return [{"said": t.strip()} for t in got["said"]] if got else []

    jobs = [(t, random.choice(MOODS), n) for t in TOPICS for n in (1, 1, 2, 2)]
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        for name, work, items in (("talks", talk, jobs), ("room", room, SOURCES * 2)):
            path = out / f"{name}.jsonl"
            if path.exists():
                continue
            with open(path, "w", encoding="utf-8") as f:
                for got in pool.map(work, items[: max(1, a.few // 10) if a.few else None]):
                    f.writelines(json.dumps(x, ensure_ascii=False) + "\n" for x in got)
            print(name, sum(1 for _ in open(path, encoding="utf-8")), flush=True)
        begin, n, kept, lost = time.time(), 0, 0, 0
        with open(done, "a", encoding="utf-8") as f:
            for i in range(0, len(rows), 64):
                if time.time() > end:
                    print("out of time")
                    break
                for got in pool.map(lambda r: phrase(a.model, r), rows[i : i + 64]):
                    if got:
                        n, kept, lost = n + 1, kept + len(got["said"]), lost + len(got["dropped"])
                        f.write(json.dumps(got, ensure_ascii=False) + "\n")
                f.flush()
                print(f"{n} of {len(rows)} requests, {kept} phrases kept, {lost} dropped, {(time.time() - begin) / max(1, n):.2f} s each", flush=True)


if __name__ == "__main__":
    main()
