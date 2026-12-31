# /// script
# requires-python = ">=3.11"
# dependencies = ["unsloth", "datasets", "huggingface_hub"]
# ///
"""LoRA for Gemma 4 E2B on a rented or free GPU (8 GB of video memory or more).

    python train.py --smoke            # 10 steps, the longest rows first: does it all work
    python train.py                    # the real run, writes out/lora
    python train.py --finish           # one card: how it does, then out/gguf
    torchrun --standalone --nproc-per-node=2 train.py    # the same run on two cards
    python train.py --data me/repo --push me/repo-out   # files from and to Hugging Face

Needs prompt.json, train.jsonl and valid.jsonl beside it (see README.md).
"""

import argparse
import json
import os
import random
import shutil
import tempfile
import time
from pathlib import Path

BASE = "unsloth/gemma-4-E2B-it"
LONGEST = 8192
CARDS = int(os.environ.get("WORLD_SIZE", 1))
FIRST = os.environ.get("RANK", "0") == "0"


def arguments():
    p = argparse.ArgumentParser()
    p.add_argument("--data", default=str(Path(__file__).parent), help="folder, or a dataset on Hugging Face")
    p.add_argument("--out", default="out")
    p.add_argument("--epochs", type=float, default=1)
    p.add_argument("--rank", type=int, default=16)
    p.add_argument("--batch", type=int, default=1)
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--finish", action="store_true", help="look at the trained model and write the GGUF")
    p.add_argument("--hours", type=float, default=9.5, help="stop learning after this long and keep the result")
    p.add_argument("--start", default="", help="folder of an earlier LoRA to go on from")
    p.add_argument("--old", type=float, default=1, help="share of the first lesson to go over again, with --start")
    p.add_argument("--rate", type=float, default=2e-4)
    p.add_argument("--resume", action="store_true", help="go on from the last saved step in --out")
    p.add_argument("--push", default="", help="private Hugging Face repository for the result")
    return p.parse_args()


def load(folder, name):
    with open(folder / f"{name}.jsonl", encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def head(prompt, row):
    """The app's prompt; what the user asked to remember stands before the folders."""
    system = prompt["system"]
    if row.get("memories"):
        known = "".join(f"  [{m['id']}] {m['text']}\n" for m in row["memories"])
        at = system.index("\n- Folders:")
        system = f"{system[:at]}\n\nMemory:\n{known}{system[at:]}"
    return [{"role": "system", "content": system}]


def size(row):
    """Characters of a conversation; about three to a token."""
    return sum(len(m["content"]) + len(json.dumps(m.get("tool_calls", ""), ensure_ascii=False)) for m in row["messages"])


def again(rows, share, seed=5):
    """The new lesson whole, of the first one only a share, so it is not forgotten."""
    rand = random.Random(seed)
    return [r for r in rows if r.get("lesson") == 2 or rand.random() < share]


def joined(rows, seed=7, room=10000):
    """Several conversations after one prompt, the way a day with JARVIS looks.
    The prompt is four thousand tokens and a request a hundred or two, so this
    is what makes the run short. The first conversation of every day has
    nothing before it, so that case is learned too. Rows with memories have a
    prompt of their own and are joined with those that remember the same.
    The app keeps the context block of the newest request only. Here every
    request keeps its own, or the replies that depend on it («не мне» → ∅,
    dates) would be learned without their reason."""
    rand = random.Random(seed)
    rows = rows[:]
    rand.shuffle(rows)
    out, open_days = [], {}
    for row in rows:
        known = json.dumps(row.get("memories") or [], ensure_ascii=False)
        day, left = open_days.pop(known, None) or ([], rand.uniform(0.6, 1) * room)
        if day and size(row) > left:
            out.append(day)
            day, left = [], rand.uniform(0.6, 1) * room
        open_days[known] = (day + [row], left - size(row))
    out += [day for day, _ in open_days.values()]
    rand.shuffle(out)
    return [{"kind": "day", "memories": day[0].get("memories"), "messages": [m for r in day for m in r["messages"]]} for day in out]


def pieces(render, prompt, row):
    """[(text, learned?), …] of one conversation: the model learns its own
    words, the rest is only read. One pass over the long prompt covers all
    the replies."""
    out, done = [], ""
    # A mistake that is put right later is read, not learned.
    learned = [True] + [m.get("learn", True) for m in row["messages"]]
    msgs = head(prompt, row) + [{k: v for k, v in m.items() if k not in ("learn", "note")} for m in row["messages"]]
    for i, m in enumerate(msgs):
        if m["role"] != "assistant":
            continue
        given, whole = render(msgs[:i], True), render(msgs[: i + 1], False)
        assert whole.startswith(given), "the chat template does not continue its own prompt"
        assert given.startswith(done), "the chat template rewrites earlier replies"
        out += [(given[len(done) :], False), (whole[len(given) :], learned[i])]
        done = whole
    return out


def fresh(rank):
    """Gemma with a LoRA that has learned nothing yet."""
    # Unsloth has to be imported before transformers.
    from unsloth import FastModel

    model, tokenizer = FastModel.from_pretrained(BASE, max_seq_length=LONGEST, load_in_4bit=True)
    model = FastModel.get_peft_model(
        model,
        finetune_vision_layers=False,
        finetune_language_layers=True,
        finetune_attention_modules=True,
        finetune_mlp_modules=True,
        r=rank,
        lora_alpha=rank,
        lora_dropout=0,
        bias="none",
        random_state=3407,
    )
    return model, tokenizer


def learned(model, folder):
    """Puts a saved LoRA into the model and makes sure that it is there."""
    from peft import load_peft_weights, set_peft_model_state_dict

    weights = load_peft_weights(folder)
    lost = set_peft_model_state_dict(model, weights).unexpected_keys
    taught = sum(bool(p.any()) for n, p in model.named_parameters() if "lora_B" in n)
    assert taught and not lost, f"the model did not get what was learned: {len(lost)} without a place, {taught} changed"
    return len(weights)


def finish(a, folder, prompt):
    """What the model writes now, on requests it has not learned from, and the
    file for Ollama. Apart from the learning: a failure here loses nothing."""
    from unsloth import FastModel

    # Opening the saved folder itself takes Unsloth many minutes on the CPU.
    model, tokenizer = fresh(a.rank)
    print(f"{learned(model, f'{a.out}/lora')} learned pieces", flush=True)
    text = getattr(tokenizer, "tokenizer", tokenizer)
    render = lambda msgs, more: tokenizer.apply_chat_template(msgs, tools=prompt["tools"], tokenize=False, add_generation_prompt=more)
    FastModel.for_inference(model)
    right, asked, by = 0, 0, {}
    for row in load(folder, "valid")[: 10 if a.smoke else 150]:
        (given, _), (wanted, _) = pieces(render, prompt, row)[:2]
        first = row["messages"][1]
        if "tool_calls" not in first or not first.get("learn", True):
            continue
        ids = text(given, add_special_tokens=False, return_tensors="pt").to(model.device)
        stop = [text.convert_tokens_to_ids(t) for t in ("<turn|>", "<|tool_response>")]
        out = model.generate(**ids, max_new_tokens=900, do_sample=False, eos_token_id=stop)
        got = text.decode(out[0][ids["input_ids"].shape[1] :], skip_special_tokens=False)
        same = got.split("<|tool_response>")[0].strip() == wanted.split("<|tool_response>")[0].strip()
        asked += 1
        right += same
        n = by.setdefault(row["kind"], [0, 0])
        n[0] += same
        n[1] += 1
    print(f"exactly the wanted action: {right} of {asked}", by)

    # The way there takes twenty gigabytes, more than Kaggle keeps of a run.
    with tempfile.TemporaryDirectory() as big:
        model.save_pretrained_gguf(f"{big}/gguf", tokenizer, quantization_method="q4_k_m")
        made = [f for f in Path(big).rglob("*.gguf") if "q4_k_m" in f.name.lower()]
        assert made, "no GGUF came out"
        Path(a.out, "gguf").mkdir(parents=True, exist_ok=True)
        for f in made:
            shutil.copy(f, Path(a.out, "gguf"))
            print(f"{f.name}: {f.stat().st_size / 2**30:.2f} GB")
    if a.push:
        from huggingface_hub import HfApi

        api = HfApi()
        api.create_repo(a.push, private=True, exist_ok=True)
        api.upload_folder(repo_id=a.push, folder_path=a.out, ignore_patterns=["steps/*"])


def main():
    a = arguments()
    import unsloth  # noqa: F401  before transformers
    import torch
    from transformers import Trainer, TrainerCallback, TrainingArguments

    folder = Path(a.data)
    if not folder.exists():
        from huggingface_hub import snapshot_download

        folder = Path(snapshot_download(a.data, repo_type="dataset"))
    prompt = json.loads((folder / "prompt.json").read_text(encoding="utf-8"))
    if a.finish:
        return finish(a, folder, prompt)

    model, tokenizer = fresh(a.rank)
    if a.start:
        print(f"goes on from {a.start}: {learned(model, a.start)} pieces", flush=True)
    text = getattr(tokenizer, "tokenizer", tokenizer)

    render = lambda msgs, more: tokenizer.apply_chat_template(msgs, tools=prompt["tools"], tokenize=False, add_generation_prompt=more)

    def rows(name, most=None):
        out = []
        source = joined(again(load(folder, name), a.old)) if name == "train" else load(folder, name)
        if most:  # The trial starts with the longest: memory runs out there or nowhere.
            source.sort(key=size, reverse=True)
            source = source[: most // 10] + source[most // 10 :: max(1, len(source) // most)]
        for row in source[:most]:
            ids, labels = [], []
            for words, learned in pieces(render, prompt, row):
                t = text(words, add_special_tokens=False)["input_ids"]
                ids += t
                labels += t if learned else [-100] * len(t)
            if len(ids) <= LONGEST:
                out.append({"input_ids": ids, "labels": labels})
            else:
                print("left out, too long:", len(ids))
        return out

    train, valid = rows("train", 400 if a.smoke else None), rows("valid")[:40]
    longest = max(len(r["input_ids"]) for r in train)
    if FIRST:
        print(f"{sum(len(r['input_ids']) for r in train) / len(train):.0f} tokens on average")
        print(f"{len(train)} conversations to learn, {len(valid)} to check, longest {longest} tokens")

    def collate(batch):
        n = max(len(r["input_ids"]) for r in batch)
        pad = lambda key, fill: torch.tensor([r[key] + [fill] * (n - len(r[key])) for r in batch])
        return {
            "input_ids": pad("input_ids", text.pad_token_id),
            "labels": pad("labels", -100),
            "attention_mask": torch.tensor([[1] * len(r["input_ids"]) + [0] * (n - len(r["input_ids"])) for r in batch]),
        }

    ends = time.time() + a.hours * 3600

    class Bell(TrainerCallback):
        """A session that runs out of time keeps nothing, so it stops by itself.
        The cards stop at the same step, or one would wait for the other."""

        def on_step_end(self, args, state, control, **_):
            late = torch.tensor(float(time.time() > ends), device=args.device)
            if CARDS > 1:
                torch.distributed.all_reduce(late, op=torch.distributed.ReduceOp.MAX)
            if late.item():
                control.should_training_stop = True

    bf16 = torch.cuda.is_bf16_supported()
    trainer = Trainer(
        model=model,
        train_dataset=train,
        eval_dataset=valid,
        data_collator=collate,
        args=TrainingArguments(
            output_dir=f"{a.out}/steps",
            per_device_train_batch_size=a.batch,
            per_device_eval_batch_size=1,
            gradient_accumulation_steps=max(1, 8 // (a.batch * CARDS)),
            num_train_epochs=a.epochs,
            max_steps=10 if a.smoke else -1,
            learning_rate=a.rate,
            warmup_steps=10,
            lr_scheduler_type="cosine",
            bf16=bf16,
            fp16=not bf16,
            logging_steps=5,
            eval_strategy="steps",
            eval_steps=10 if a.smoke else 100,
            save_steps=100,
            save_total_limit=2,
            remove_unused_columns=False,
            report_to="none",
            disable_tqdm=True,
            ddp_find_unused_parameters=False,
            seed=3407,
        ),
        callbacks=[Bell()],
    )
    done = trainer.train(resume_from_checkpoint=a.resume)
    per_step = done.metrics["train_runtime"] / max(1, trainer.state.global_step)
    steps = -(-len(joined(again(load(folder, "train"), a.old))) // 8) * a.epochs
    if not FIRST:
        return
    print(f"most memory taken: {torch.cuda.max_memory_reserved() / 2**30:.1f} GB")
    print(f"{per_step:.1f} s per step, a full run is about {per_step * steps / 3600:.1f} h")

    model.save_pretrained(f"{a.out}/lora")
    tokenizer.save_pretrained(f"{a.out}/lora")


if __name__ == "__main__":
    main()
