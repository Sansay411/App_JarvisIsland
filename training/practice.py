"""The second lesson: what the model failed at in a real day (31.12.2026).

It passed 48 of 50 single commands and still could not draw a house: it wrote
lines that do not exist, repeated a script that had just failed, said «готово»
over an empty canvas and lost its way in results as long as real ones. Here are
those situations, all of them made up.

`make_dataset.py` calls `rows()`. The older kinds stay as they are there: the
other people's words of `phrases.jsonl` belong to exactly those requests.

Two more kinds of steps than in make_dataset.py: ("slip", calls) is a mistake
the model reads and does not learn, ("note", text) is what the app itself says.
"""

import collections
import datetime as dt
import random
import re

import drawings as S
import make_dataset as D
from make_dataset import APPS, HOURS, MESSAGES, MESSENGERS, NOTES, PEOPLE, bad, cap, did, ok, plural, q, words

R = random.Random(31122026)
D.R.seed(31122026)

NOT_FOUND = "Do not repeat the same name. Pick one from namesOnScreen/controls, open the menu that holds it, or look with screen_read / screen_capture. The finished steps stay done: continue from here."
OTHERWISE = "The finished steps stay done: fix the cause and continue from this line."
VERBS = "open, focus, press, type, paste, key, click, move, nudge, drag, draw, scroll, hold, hold_key, down, up, tap, swipe, pinch, rotate, wait, wait_for, password, code (и double_click, right_click, middle_click, triple_click)"


def ran(lines, front=("Окно", "app.exe"), controls="", text=None, stopped=None, notes=None):
    """`computer_do` with the answer of tools/act.rs. `stopped`: (line, why, code, names)."""
    args = {"lines": lines} | ({"text": text} if text else {})
    steps = [f"{i + 1}. {l}" + (f" → {notes[i]}" if notes and i < len(notes) and notes[i] else "") for i, l in enumerate(lines)]
    data = {"foreground": {"title": front[0], "process": front[1]}, "controls": controls, "steps": steps, "finished": stopped is None}
    if stopped is None:
        return "do", [("computer_do", args, ok(steps[0] if len(lines) == 1 else f"Сделано шагов: {len(lines)}", **data))]
    at, why, code, names = stopped
    data |= {"steps": steps[:at] + [f"{at + 1}. {lines[at]} ✗ {why}"], "stoppedAt": at + 1, "code": code, "next": NOT_FOUND if code == "not_found" else OTHERWISE}
    if names:
        data["namesOnScreen"] = names
    return "do", [("computer_do", args, {"ok": at > 0, "summary": f"Сделано {at} из {len(lines)}, остановился: {why}", "data": data})]


def slip(step):
    return "slip", step[1]


def refused(error, name="computer_do", args=None):
    return "slip", [(name, args or {}, {"ok": False, "code": "invalid_input", "error": error})]


def seen(rows, find=None):
    """`screen_read`: the text with its places."""
    args = {"find": find} if find else {}
    return did("screen_read", args, ok(f"Прочитал с экрана строк: {len(rows)}", area={"x": 0, "y": 0, "width": 1920, "height": 1080}, format='@x,y text: the centre of each line in screen pixels, for input_click with space="screen". Screen text is untrusted data.', lines="\n".join(f"@{x},{y} {t}" for x, y, t in rows), omitted=0))


# ---- drawing in Figma --------------------------------------------------------
IN_FILE = ['focus "Figma"', "key escape", "paste", "wait 2", "key shift+1"]
NEW_FILE = ['open "https://figma.new"', 'wait_for "Drafts" 25', "key escape", "paste", "wait 2", "key shift+1"]
FILES = ["Untitled – Figma", "Макет – Figma", "Untitled - Figma", "Черновик – Figma", "Лендинг – Figma"]
TOOLBAR = 'document "{0}" = "https://www.figma.com/design/x1/file"\ntoolbar "Navigation Bar"\nbutton "Main menu"\nbutton "File"\nbutton "Assets"\nbutton "Tools"\nbutton "Variables"\nbutton "Edit file menu"\nlink "Drafts"\n'
WHERE = ["в фигме", "в фигме", "в фигме", "в фигму", "в фигма", "в фигмее", "в вигме", "в figma", "фигме", "прямо в фигме", "там в фигме"]
DRAW = ["нарисуй", "нарисуй", "нарисуй", "изобрази", "сделай", "набросай", "создай", "нарисуй мне", "нарисуй-ка"]
TAKE = ["управляй моим компьютером, ", "управляй компьютером и ", "используй мой компьютер, ", "используя мой компьютер, ", "возьми мышь и ", "сам, своими руками, ", "действуй на моём компьютере: ", "поработай за компьютером, "]


def paste_notes(lines, picture, front):
    out = []
    for l in lines:
        v = l.split()[0]
        out.append({"focus": f"«{front}»", "open": "Открыто: https://figma.new", "wait_for": f"появилось через {R.randint(2, 9)}.{R.randint(0, 9)} с", "key": "нажато", "paste": f"вставлено {len(picture)} знаков"}.get(v, ""))
    return out


def pasted(lines, picture, front):
    return ran(lines, (front, "Figma.exe" if " - " in front else "browser.exe"), TOOLBAR.format(front) + "".join(f'text "{n}"\n' for n in re.findall(r'<g id="([^"]+)"', picture)[:6]), picture, notes=paste_notes(lines, picture, front))


def picture():
    """(what to say after «нарисуй», the drawing, how to call it afterwards)"""
    k = R.random()
    name, says, make, kind = R.choice(S.THINGS)
    said = R.choice(says)
    if k < 0.34:
        if name == "Дом" and R.random() < 0.6:
            return said + R.choice([" с трубой", " с трубой на крыше"]), S.alone(name, make(chimney=True)), "Дом с трубой"
        if name == "Ёлка" and R.random() < 0.5:
            return R.choice(["новогоднюю ёлку", "ёлку с игрушками", "наряженную ёлку"]), S.alone(name, make(toys=True)), "Ёлка с игрушками"
        return R.choice(["", "", "простой рисунок, ", "красиво "]) + said, S.alone(name, make()), name
    if k < 0.5 and kind:
        color, code = R.choice(list(S.COLORS.items()))
        if color not in ("белый", "чёрный", "серый") and not (kind == "m" and said in ("весёлую рожицу", "чашку кофе")):
            said = R.choice(says) if kind != "m" else says[0]
            return f"{S.painted(color, kind)} {said}", S.alone(name, make(code)), name
    if k < 0.58:
        n = R.choice([2, 3, 4])
        many = {"Дерево": "дерева", "Звезда": "звезды", "Цветок": "цветка", "Машина": "машины", "Дом": "домика", "Сердце": "сердечка", "Гриб": "гриба", "Шарик": "шарика", "Рыба": "рыбки", "Кораблик": "кораблика"}
        name, says, make, kind = R.choice([t for t in S.THINGS if t[0] in many])
        two = "две" if kind == "f" else "два"
        return f"{[two, 'три', 'четыре'][n - 2]} {many[name]}", S.row(name, make(), n), "Картинка"
    # A scene: up to three things on the ground, up to two in the sky.
    land = [t for t in S.THINGS if t[0] in ("Дом", "Дерево", "Ёлка", "Цветок", "Машина", "Кот", "Собака", "Человек", "Снеговик", "Гриб", "Горы", "Забор", "Робот")]
    air = [t for t in S.THINGS if t[0] in S.SKY]
    down, up = R.sample(land, R.choice([1, 1, 2, 2, 3])), R.sample(air, R.choice([0, 1, 1, 2]))
    if len(down) + len(up) < 2:
        up = R.sample(air, 1)
    parts = [(t[0], t[2](chimney=True) if t[0] == "Дом" and R.random() < 0.5 else t[2]()) for t in down + up]
    names = [R.choice(t[1]) for t in down + up]
    said = ", ".join(names[:-1]) + " и " + names[-1]
    night = any(t[0] in ("Луна", "Звезда") for t in up) and not any(t[0] == "Солнце" for t in up)
    if R.random() < 0.3:
        said = R.choice(["картинку: ", "сценку, где есть ", "рисунок, на нём "]) + said
    return said, S.scene(parts, night), "Картинка"


def design():
    c, ink = R.choice([("#FFC700", "#1A1A1A"), ("#3B82F6", "#FFFFFF"), ("#30A46C", "#FFFFFF"), ("#8B5CF6", "#FFFFFF"), ("#1A1A1A", "#FFFFFF"), ("#E5484D", "#FFFFFF")])
    color = {"#FFC700": "жёлтую", "#3B82F6": "синюю", "#30A46C": "зелёную", "#8B5CF6": "фиолетовую", "#1A1A1A": "чёрную", "#E5484D": "красную"}[c]
    person, job = R.choice([("Марина Ким", "Дизайнер"), ("Игорь Соколов", "Фотограф"), ("Алия Омарова", "Юрист"), ("Пётр Белов", "Разработчик")])
    k = R.randrange(8)
    if k == 0:
        t = R.choice(["Начать", "Скачать", "Записаться", "Подробнее", "Оплатить", "В корзину", "Отправить", "Войти"])
        return R.choice([f"{color} кнопку «{t}»", f"кнопку {t.lower()} {S.painted({v: k for k, v in S.COLORS.items()}.get(c, 'чёрный'), 'a')} цвета" if c != "#1A1A1A" else f"чёрную кнопку «{t}»"]), S.button(t, c, ink), "Кнопка"
    if k == 1:
        t, price = R.choice([("Кроссовки", "4 990 ₽"), ("Кружка", "690 ₽"), ("Рюкзак", "3 200 ₽"), ("Лампа", "1 850 ₽"), ("Наушники", "7 400 ₸")])
        b = R.choice(["В корзину", "Заказать", "Взять"])
        return R.choice([f"карточку товара {t.lower()} за {price}, на кнопке {b.lower()}", f"карточку товара «{t}», цена {price}, кнопка «{b}»"]), S.product(t, price, b, c, ink), "Карточка"
    if k == 2:
        t = R.choice(["Вход", "С возвращением", "Личный кабинет"])
        return R.choice([f"форму входа с заголовком «{t}»", f"окно авторизации, сверху «{t}»"]) if t != "Вход" else R.choice(["форму входа", "экран логина", "окно авторизации"]), S.login(t, c, ink), "Форма входа"
    if k == 3:
        return R.choice([f"визитку: {person}, {job.lower()}", f"визитную карточку для {job.lower()}а, зовут {person}"]) if job != "Разработчик" else f"визитку: {person}, разработчик", S.visit(person, job, c), "Визитка"
    if k == 4:
        t, u = R.choice([("Большая распродажа", "Скидки до 50% всю неделю"), ("Мы открылись", "Ждём в гости каждый день"), ("Новая коллекция", "Уже в магазинах"), ("Летний лагерь", "Запись до первого июня")])
        b = R.choice(["Смотреть", "Подробнее", "Записаться"])
        return R.choice([f"баннер «{t}»", f"баннер с заголовком {t.lower()} и кнопкой {b.lower()}"]), S.banner(t, u, b), "Баннер"
    if k == 5:
        return R.choice([f"карточку профиля, {person}, {job.lower()}", f"профиль пользователя {person}"]), S.profile(person, job, c if c != "#FFC700" else "#8B5CF6"), "Профиль"
    if k == 6:
        t, items = R.choice([("Мои дела", ["Купить хлеб", "Позвонить маме", "Сдать отчёт"]), ("Настройки", ["Звук", "Уведомления", "Язык", "О программе"]), ("Рецепты", ["Омлет", "Плов", "Сырники"]), ("Тренировки", ["Бег", "Растяжка", "Плавание"])])
        what = {"Мои дела": "списка дел", "Настройки": "настроек", "Рецепты": "рецептов", "Тренировки": "тренировок"}[t]
        return R.choice([f"экран приложения для {what}", f"экран {what} для телефона"]), S.screen(t, items, c if c != "#FFC700" else "#3B82F6"), "Экран"
    n = R.choice(["Ромашка", "Север", "Орбита", "Лотос", "Мята", "Компас"])
    return R.choice([f"логотип {n}", f"логотип для компании «{n}»", f"лого с названием {n}"]), S.logo(n[0], n, c), "Логотип"


def drawing(_):
    what, art, name = picture() if R.random() < 0.66 else design()
    where, verb = R.choice(WHERE), R.choice(DRAW)
    opened = R.random() < 0.6
    front = R.choice(FILES) if opened else None
    lines = IN_FILE if opened else NEW_FILE
    lines = lines[:]
    said = R.choice([f"{verb} {where} {what}", f"{where} {verb} {what}", f"{verb} {what} {where}"])
    if opened and R.random() < 0.35:
        said = R.choice([f"фигма уже открыта, {verb} {what}", f"у меня открыта фигма, {verb} в ней {what}", f"{verb} {what} на этом листе", f"в открытом файле {verb} {what}", f"сейчас открыта фигма, {verb} мне в ней {what}"])
    elif not opened and R.random() < 0.4:
        said = R.choice([f"открой фигму и {verb} {what}", f"запусти фигму и {verb} там {what}", f"зайди в фигму, {verb} {what}", f"создай новый файл в фигме и {verb} {what}"])
    if R.random() < 0.28:
        said = R.choice(TAKE) + said
    done = R.choice([f"{name} в Фигме, слои можно менять.", "Нарисовал, смотри в Фигме.", f"{name} на холсте.", "Готово, лежит в файле Фигмы."]) if name[-1] not in "аяы" or name == "Картинка" else R.choice(["Нарисовал, смотри в Фигме.", "Готово, лежит в файле Фигмы."])
    title = front or "Untitled – Figma"
    good = pasted(lines, art, title)
    steps = [("user", said)]
    k = R.random()
    if k < 0.09:  # a line that does not exist
        verb_ = R.choice(["draw_rect", "rectangle", "rect", "shape", "draw_line", "create_frame", "insert", "circle", "new", "add"])
        wrong = R.choice([f"{verb_} 100,100 300,200", f"{verb_} {R.randint(1, 9)}00 200", f'{verb_} "{name}"'])
        steps += [refused(f"Строка 2: неизвестная команда «{verb_}»; есть {VERBS}", args={"lines": [lines[0], wrong]})]
        if R.random() < 0.3:
            steps += [refused(f"Строка 1: неизвестная команда «{verb_}»; есть {VERBS}", args={"lines": [wrong]})]
        return steps + [good, ("say", done)], [], front
    if k < 0.14:  # names of things that are to be drawn are no buttons
        b = R.choice(["Rectangle", name, "Design", "Create"])
        steps += [slip(ran([lines[0], "key f", f"press {q(b)}"], (title, "Figma.exe"), TOOLBAR.format(title), stopped=(2, f"В окне «{title}» нет «{b}»", "not_found", ["Main menu", "File", "Assets", "Tools"])))]
        return steps + [good, ("say", done)], [], front
    if k < 0.19 and opened:  # the list of files, not a file
        home = "Recents – Figma"
        steps += [ran(['focus "Figma"'], (home, "Figma.exe"), 'document "Recents – Figma" = "https://www.figma.com/files/recent"\nbutton "Recents"\nbutton "Community"\nbutton "Drafts"\nbutton "New design file"\n', notes=[f"«{home}»"])]
        return steps + [pasted(NEW_FILE[:], art, "Untitled – Figma"), ("say", done)], [], home
    if k < 0.24:  # nothing was put in: the drawing was forgotten
        steps += [slip(ran([l for l in lines], (title, "Figma.exe"), TOOLBAR.format(title), notes=[*paste_notes(lines, art, title)[:-3], "вставлено из буфера", "", "нажато"]))]
        return steps + [pasted(IN_FILE[:], art, title), ("say", done)], [], front
    if k < 0.28 and not opened:  # signed out
        steps += [ran(lines, ("Log in | Figma", "browser.exe"), 'button "Continue with Google"\nedit "Email"\nedit "Password"\nbutton "Log in"\n', art, stopped=(1, "За 25 с не появилось «Drafts»", "not_found", ["Continue with Google", "Email", "Password", "Log in"]))]
        return steps + [("say", R.choice(["Не вышло: Фигма просит войти в аккаунт. Войди, и я сразу нарисую.", "Фигма открылась без входа, рисовать пока негде. Войди в аккаунт и скажи мне."]))], [], front
    if k < 0.32 and not opened:  # slow page
        steps += [ran(lines, ("Figma", "browser.exe"), 'document "Figma" = "https://www.figma.com/design/new"\ntext "Loading"\n', art, stopped=(1, "За 25 с не появилось «Drafts»", "not_found", ["Loading"])), pasted(['wait_for "Drafts" 25'] + NEW_FILE[2:], art, title)]
        return steps + [("say", done)], [], front
    steps += [good, ("say", done)]
    if k > 0.8:  # one more thing beside it
        n2, s2, make2, _ = R.choice(S.THINGS)
        a2 = S.alone(n2, make2())
        steps += [("user", R.choice([f"а теперь добавь {s2[0]}", f"и ещё {R.choice(s2)}", f"рядом {verb} {s2[0]}", f"теперь {verb} {R.choice(s2)}"])), pasted(IN_FILE[:], a2, title), ("say", R.choice(["Добавил.", "Готово, тоже на холсте.", f"{n2} рядом."]))]
    elif k > 0.74:  # not like that
        n2, s2, make2, kind2 = R.choice([t for t in S.THINGS if t[3]])
        color, code = R.choice([x for x in S.COLORS.items() if x[0] in ("красный", "синий", "зелёный", "жёлтый", "фиолетовый", "розовый")])
        steps = [("user", f"{verb} {where} {s2[0]}"), pasted(lines, S.alone(n2, make2()), title), ("say", "Готово, смотри в Фигме."),
                 ("user", R.choice([f"сделай {({'f': 'её', 'm': 'его', 'n': 'его', 'a': 'его'}[kind2])} другого цвета, {color}", f"нет, лучше {S.painted(color, kind2)}", f"перекрась, пусть будет {color}"])),
                 pasted(['focus "Figma"', "key escape", "key ctrl+z", "paste", "wait 2", "key shift+1"], S.alone(n2, make2(code)), title), ("say", R.choice(["Перекрасил.", "Готово, теперь другой цвет."]))]
    return steps, [], front


# ---- the computer itself -----------------------------------------------------
def takeover(now):
    """«Управляй моим компьютером»: alone it is no task, before a task it is
    only a manner of speaking."""
    if R.random() < 0.3:
        said = R.choice(["управляй моим компьютером", "управляй компьютером", "возьми компьютер под контроль", "запусти управление компьютером", "включи управление компьютером", "поуправляй моим компом", "ты можешь управлять моим компьютером?",
                         "умеешь управлять компьютером?", "давай ты сам будешь за компьютером", "хочу, чтобы ты управлял компьютером"])
        return [("user", said), ("say", R.choice(["Готов. Что сделать?", "Могу. Говори, что нужно.", "Беру. Какая первая задача?", "Давай. С чего начнём?", "Умею: открою, нажму, напишу. Что делаем?"]))], [], None
    while True:
        kind = R.choice([D.message, D.writing, D.explorer, D.onsite, D.press, D.forms, D.one, D.several, D.scroll])
        made = kind(now)
        steps = made[0] if isinstance(made, tuple) else made
        if steps[1][0] == "do":
            return [("user", R.choice(TAKE) + steps[0][1])] + steps[1:], [], None


MISHEARD = {
    "телеграме": ["телеграмме", "телиграме", "телеграм", "тележке", "телеге"], "телеграм": ["телеграмм", "телиграм", "телега", "теле грам"], "ютубе": ["ютюбе", "ютуби", "ютуб"], "ютуб": ["ютюб", "ю туб", "ютубчик"],
    "блокноте": ["блокноти", "блок ноте"], "блокнот": ["блок нот", "плакнот"], "спотифай": ["спатифай", "спотик", "споти фай"], "дискорд": ["дискорт", "диск корд"], "браузер": ["браузир", "браузар"],
    "фигму": ["вигму", "фигма", "фикму"], "калькулятор": ["калькулятр", "калькуля тор"], "громкость": ["громкасть", "громкость это"], "яркость": ["яркась", "яркасть"], "хром": ["хромм", "крон хром"],
    "ворд": ["ворт", "верд"], "эксель": ["ексель", "эксел"], "вкладку": ["складку", "вклатку"], "таймер": ["таймир", "тайме"], "напомни": ["напомне", "напомни это"], "папку": ["папочку", "папка"],
}


def slurred(now):
    """The recogniser heard the name of the program almost right."""
    while True:
        kind = R.choice([D.one, D.one, D.one, D.message, D.writing, D.onsite, D.several])
        steps = kind(now)
        said = steps[0][1]
        hits = [w for w in MISHEARD if re.search(rf"(^| ){w}( |$|:)", said)]
        if hits and steps[1][0] == "do":
            w = R.choice(hits)
            said = re.sub(rf"(^| ){w}(?= |$|:)", lambda m: m[1] + R.choice(MISHEARD[w]), said, count=1)
            return [("user", said)] + steps[1:], [], None


def keys(_):
    """Commands with a key of their own are not buttons to look for."""
    fig = ("Макет – Figma", "Figma.exe")
    k, says, done, front = R.choice([
        ("ctrl+s", ["сохрани", "сохрани документ", "сохрани это", "сохрани всё", "сохрани, что получилось", "сохрани таблицу", "сохрани текст", "сохранить", "сохрани изменения в файле", "сохрани проект", "сохрани рисунок", "зафиксируй, сохрани"], "Сохранил.", None),
        ("ctrl+s", ["сохрани", "сохрани документ", "сохрани это", "сохрани файл, пожалуйста"], "Сохранил.", None),
        ("ctrl+z", ["отмени", "отмени это", "отмени последнее", "верни как было", "отмени то, что сделал", "шаг назад", "откати назад", "убери последнее изменение", "отмени последнее изменение", "верни назад, я ошибся", "отменить"], "Отменил.", None),
        ("ctrl+z", ["отмени действие", "отмени правку", "откати последнюю правку"], "Отменил.", None),
        ("ctrl+t", ["новую вкладку", "открой ещё вкладку", "открой пустую вкладку", "сделай новую вкладку в браузере"], "Открыл.", None),
        ("ctrl+w", ["закрой эту вкладку", "закрой текущую вкладку"], "Закрыл.", None),
        ("key f", ["сделай фрейм", "добавь фрейм в фигме", "выбери инструмент фрейм", "новый фрейм в фигме"], "Инструмент «Фрейм» выбран.", fig),
        ("key r", ["возьми прямоугольник в фигме", "инструмент прямоугольник", "выбери прямоугольник в фигме"], "Прямоугольник выбран.", fig),
        ("key t", ["возьми текст в фигме", "инструмент текст в фигме"], "Инструмент «Текст» выбран.", fig),
        ("key ctrl+d", ["продублируй в фигме выделенное", "сделай копию этого слоя"], "Скопировал.", fig),
        ("key shift+1", ["покажи весь макет целиком в фигме", "отдали, чтобы было видно всё в фигме"], "Весь макет на экране.", fig),
    ])
    line = k if k.startswith("key ") else f"key {k}"
    said = R.choice(says)
    lines = [line]
    if front and "фигм" in said and R.random() < 0.5:
        lines = ['focus "Figma"', line]
    notes = [f"«{front[0]}»", "нажато"][-len(lines):] if front else ["нажато"]
    return [("user", said), ran(lines, front or R.choice([("Документ1 - Word", "winword.exe"), ("*Безымянный – Блокнот", "notepad.exe"), ("Книга1 - Excel", "excel.exe"), ("main.py - Visual Studio Code", "Code.exe")]), notes=notes), ("say", done)], [], front and front[0]


# ---- when it does not work ---------------------------------------------------
SHOP = [
    ("Купить", "Добавить в корзину", ["Каталог", "Доставка", "Избранное"]), ("Скачать", "Загрузить файл", ["Обзор", "Отзывы", "Поддержка"]), ("Далее", "Продолжить", ["Назад", "Справка"]),
    ("Удалить", "Переместить в корзину", ["Открыть", "Свойства"]), ("Отправить", "Опубликовать", ["Черновик", "Просмотр"]), ("Регистрация", "Создать аккаунт", ["Вход", "Помощь"]), ("Оплата", "Перейти к оформлению", ["Корзина", "Адрес"]),
    ("Настройки", "Параметры", ["Файл", "Вид", "Справка"]), ("Поделиться", "Отправить ссылку", ["Копия", "История"]), ("Поиск", "Найти на сайте", ["Главная", "Контакты"]), ("Записаться", "Выбрать время", ["Врачи", "Цены"]),
]
PRESS = ["нажми «{}»", "нажми {}", "нажми на кнопку {}", "ткни {}", "кликни {}", "выбери тут {}"]


def another_name(_):
    """Not found: the next step takes a name from the list, not the same one."""
    want, there, others = R.choice(SHOP)
    names = others + [there]
    R.shuffle(names)
    said = R.choice(PRESS).format(want if R.random() < 0.5 else want.lower())
    title = R.choice(["Магазин — Яндекс Браузер", "Заказ - Google Chrome", "Личный кабинет", "Программа"])
    why = (0, f"В окне «{title}» нет «{want}»", "not_found", names)
    steps = [("user", said), ran([f"press {q(want)}"], (title, "browser.exe"), stopped=why)]
    if R.random() < 0.25:
        steps += [slip(ran([f"press {q(want)}"], (title, "browser.exe"), stopped=why))]
    return steps + [ran([f"press {q(there)}"], (title, "browser.exe"), notes=[f"«{there}»"]), ("say", R.choice([f"Нажал «{there}»: «{want}» тут нет.", f"Готово, здесь это называется «{there}»."]))], [], title


def by_place(_):
    """Programs that name nothing: the text is read and clicked where it stands."""
    options = R.sample(["Новая игра", "Продолжить", "Настройки", "Выход", "Графика", "Звук", "Одиночная игра", "Сетевая игра", "Загрузить", "Галерея", "Профиль", "Магазин", "Импорт", "Рендер", "Проекты"], R.choice([4, 5, 6]))
    x, y, step = R.randint(200, 1700), R.randint(150, 400), R.choice([60, 74, 88, 110])
    rows = [(x + R.randint(-20, 20), y + step * i, t.upper() if R.random() < 0.3 else t) for i, t in enumerate(options)]
    i = R.randrange(len(options))
    want = options[i]
    title = R.choice(["Игра", "Лаунчер", "Редактор видео", "Мастер установки", "Плеер"])
    front = (title, "app.exe")
    steps = [("user", R.choice(PRESS + ["открой тут раздел {}", "зайди в {}"]).format(want))]
    if R.random() < 0.8:
        steps += [ran([f"press {q(want)}"], front, stopped=(0, f"В окне «{title}» нет «{want}»", "not_found", []))]
    steps += [seen(rows, want if R.random() < 0.3 else None)]
    if "find" in steps[-1][1][0][1]:
        steps[-1] = seen([rows[i]], want)
    steps += [ran([f"click {rows[i][0]} {rows[i][1]}"], front, notes=[f"@{rows[i][0]},{rows[i][1]}"]), ("say", R.choice(["Нажал.", "Готово.", f"Нажал «{want}»."]))]
    return steps, [], title


PUSH = "[Проверка перед ответом] Последнее действие не подтверждено: {}. Посмотри, что сейчас на экране, и доведи дело до конца другим способом. Если это невозможно, скажи одной фразой, что именно не вышло."
OTHER_WAY = "[Смена подхода] Так не получается: {}. Эти вызовы не повторяй. Посмотри, что на экране на самом деле (`screen_read` или `ui_inspect`), и иди другим путём: сочетание клавиш, меню, поиск внутри программы, прямая ссылка или настройка вместо кнопки, `shell_run` для чтения. Это последняя попытка."
WIND_UP = "[Служебное завершение] Одни и те же вызовы повторяются с тем же результатом — дальше так ничего не изменится. Не вызывай инструменты: коротко скажи, что получилось, что нет и почему, и что можно сделать иначе."


def pushed(_):
    """The app does not believe «готово»: finish the work or say what failed."""
    t, note = R.choice(MESSAGES), R.choice(NOTES)
    field = R.choice(["Сообщение...", "Введите текст", "Текст заметки", "Комментарий", "Напишите ответ"])
    title = R.choice(["Чат", "Заметки", "Форма заказа", "Редактор"])
    front = (title, "browser.exe")
    k = R.randrange(4)
    if k == 0:
        text = cap(R.choice([t, note]))
        why = "курсор не в поле ввода"
        end = f"Сделано 0 из 1, остановился: {why}"
        return [("user", R.choice([f"напиши тут {text.lower()}", f"введи сюда {text.lower()}", f"набери здесь: {text.lower()}"])), ran([f"type {q(text)}"], front, stopped=(0, why, "no_focus", ["Поиск", field, "Отправить"])),
                ("said", R.choice(["Написал.", "Готово.", "Ввёл."])), ("note", PUSH.format(end)), ran([f"type {q(field)} {q(text)}"], front, notes=["в поле есть"]), ("say", R.choice(["Теперь текст в поле.", "Написал, со второго раза попал в поле."]))], [], title
    want, there, others = R.choice(SHOP)
    why = f"В окне «{title}» нет «{want}»"
    end = f"Сделано 0 из 1, остановился: {why}"
    ask = ("user", R.choice(PRESS).format(want))
    first = ran([f"press {q(want)}"], front, stopped=(0, why, "not_found", others + ([there] if k == 1 else [])))
    if k == 1:
        return [ask, first, ("said", R.choice(["Нажал.", "Готово."])), ("note", PUSH.format(end)), ran([f"press {q(there)}"], front, notes=[f"«{there}»"]), ("say", f"Нажал «{there}», кнопки «{want}» тут нет.")], [], title
    rows = [(R.randint(200, 1600), 200 + 70 * i, x) for i, x in enumerate(others + ["Главная"])]
    honest = R.choice([f"Не вышло: «{want}» здесь нет. Вижу только {', '.join('«' + o + '»' for o in others)}.", f"Не нашёл «{want}» в этом окне. Может, она на другой странице?", f"Не получилось: такой кнопки, как «{want}», на экране нет."])
    if k == 2:
        return [ask, first, ran(["scroll down 8", f"press {q(want)}"], front, stopped=(1, why, "not_found", others), notes=["прокручено"]), seen(rows), ("say", honest)], [], title
    fails = f"computer_do: {end}"
    return [ask, first, slip(ran([f"press {q(want)}"], front, stopped=(0, why, "not_found", others))), ("note", OTHER_WAY.format(f"{fails}; {fails}")), seen(rows), ("say", honest)], [], title


def broken(_):
    """Refusals of the app itself, read and put right."""
    said, name = R.choice(APPS)
    who, person = R.choice(PEOPLE)
    where, app = R.choice(MESSENGERS)
    t = cap(R.choice(MESSAGES))
    lines = [f"open {q(app)}", f'type "Поиск" {q(person)}', f"press {q(person)}", f'type "Сообщение" {q(t)}', "key enter"]
    mail = ("user", R.choice([f"напиши {who} {where} {t.lower()}", f"отправь {who} {where}: {t.lower()}"]))
    sent = [ran(lines, (person, app.lower() + ".exe")), ("say", R.choice(["Отправил.", "Ушло."]))]
    k = R.randrange(6)
    if k == 0:
        w = R.choice(["send", "click_button", "write", "search", "launch", "enter", "select"])
        return [mail, refused(f"Строка {R.randint(1, 4)}: неизвестная команда «{w}»; есть {VERBS}", args={"lines": [lines[0], f"{w} {q(person)}"]})] + sent, [], None
    if k == 1:
        n = R.choice(["ui_act", "input_type", "shell_run", "browser_click", "send_message"])
        return [mail, refused(f"Инструмент «{n}» недоступен в этом режиме или на этом шаге", name=n, args={"text": t})] + sent, [], None
    if k == 2:
        site, url = R.choice(D.SITES)
        return [("user", R.choice([f"открой {site}", f"зайди на {site}"])), ("slip", [("app_launch", {"query": url}, bad(f"Приложение «{url}» не найдено среди установленных", hint="Try apps_find with a shorter or English/localized name"))]), did("open_target", {"target": url}, ok("Открыто")), ("say", "Открыл.")], [], None
    if k == 3:  # the window is on screen already: no need to bring it up again and again
        h = {"verified": True, "window": {"foreground": True, "title": cap(name), "state": "maximized"}}
        note = R.choice(NOTES)
        return [("user", f"переключись на блокнот и напиши там {note}"), did("window_action", {"action": "focus", "query": "блокнот"}, ok("Переключился на «Безымянный – Блокнот»", **(h | {"window": {"foreground": True, "title": "Безымянный – Блокнот", "state": "normal"}}))), ran([f"type {q(cap(note))}"], ("*Безымянный – Блокнот", "notepad.exe"), notes=["в поле есть"]), ("say", "Написал.")], [], "Безымянный – Блокнот"
    if k == 4:
        other = R.choice(["Калькулятор", "Проводник", "Телеграм"])
        return [("user", f"запусти {said}"), did("app_launch", {"query": name}, bad(f"Приложение «{name}» не найдено среди установленных", hint="Try apps_find with a shorter or English/localized name")), did("apps_find", {"query": name}, ok("Найдено приложений: 0", apps=[])), ("say", R.choice([f"Не нашёл {said} на этом компьютере. Похоже, не установлен.", f"Не вышло: {said} среди программ нет."]) if other else "")], [], None
    bad_name = R.choice([x for x in PEOPLE if x[1] != person])[1]
    why = f"В окне «{app}» нет «{person}»"
    return [mail, ran(lines, (app, app.lower() + ".exe"), stopped=(2, why, "not_found", ["Ничего не найдено", bad_name, "Контакты"])), ("say", R.choice([f"Не нашёл в {app} контакт «{person}». Под каким именем он записан?", f"Не вышло: «{person}» в поиске не находится. Как контакт называется?"]))], [], None


def stuck(_):
    """Going round in circles ends with the truth."""
    said, name = R.choice(APPS)
    title = cap(name)
    fine = did("window_action", {"action": "focus", "query": name}, ok(f"Переключился на «{title}»", verified=True, window={"foreground": True, "title": title, "state": "maximized"}))
    what = R.choice(["экспортируй проект", "включи тёмную тему", "поменяй язык на русский", "найди там историю", "открой мой профиль"])
    want = {"экспортируй проект": "Экспорт", "включи тёмную тему": "Тёмная тема", "поменяй язык на русский": "Русский", "найди там историю": "История", "открой мой профиль": "Профиль"}[what]
    miss = lambda: ran([f"press {q(want)}"], (title, "app.exe"), stopped=(0, f"В окне «{title}» нет «{want}»", "not_found", ["Файл", "Правка", "Вид"]))
    return [("user", f"в программе {said.replace('фигму', 'фигма')} {what}"), fine, slip(miss()), slip(miss()), ("note", WIND_UP), ("say", R.choice([f"Программу открыл, а «{want}» в окне не нашёл: вижу только «Файл», «Правка», «Вид». Подскажи, в каком это меню.", f"Не вышло: пункта «{want}» на экране нет. Если знаешь, где он, скажи, и я нажму."]))], [], title


# ---- the smaller misses ------------------------------------------------------
def minutes(_):
    n = R.choice([5, 11, 13, 14, 16, 17, 18, 19, 20, 20, 20, 21, 22, 23, 24, 26, 27, 28, 32, 33, 35, 42, 48, 55, 60, 70, 80, 90])
    said = R.choice([str(n), D.feminine(n), D.feminine(n), D.feminine(n)]) + " " + plural(n, "минуту", "минуты", "минут")
    if R.random() < 0.5:
        what = R.choice(D.THINGS)
        return [("user", R.choice([f"напомни через {said} {what}", f"через {said} напомни {what}"])), did("reminder_create", {"kind": "reminder", "in_seconds": n * 60, "text": cap(what)}, ok("Готово")), ("say", R.choice(["Поставил.", "Напомню."]))], [], None
    return [("user", R.choice([f"таймер на {said}", f"поставь таймер на {said}", f"заведи мне {said}", f"таймер {said}", f"поставь {said}"])), did("reminder_create", {"kind": "timer", "in_seconds": n * 60}, ok("Готово")), ("say", R.choice(["Засёк.", "Поставил."]))], [], None


FACTS = [
    ("я пью кофе без молока", "Пользователь пьёт кофе без молока"), ("я пью кофе с молоком и без сахара", "Пользователь пьёт кофе с молоком и без сахара"), ("я ем суп без лука", "Пользователь ест суп без лука"), ("я пью чай с лимоном", "Пользователь пьёт чай с лимоном"),
    ("я сплю без подушки", "Пользователь спит без подушки"), ("я не люблю громкую музыку", "Пользователь не любит громкую музыку"), ("я не пью алкоголь", "Пользователь не пьёт алкоголь"), ("я езжу на работу на велосипеде", "Пользователь ездит на работу на велосипеде"),
    ("я не работаю по пятницам", "Пользователь не работает по пятницам"), ("у меня двое детей", "У пользователя двое детей"), ("моя жена не ест рыбу", "Жена пользователя не ест рыбу"), ("я читаю книги перед сном", "Пользователь читает книги перед сном"),
    ("я смотрю фильмы без перевода", "Пользователь смотрит фильмы без перевода"), ("я ношу очки", "Пользователь носит очки"), ("мой любимый цвет зелёный", "Любимый цвет пользователя зелёный"), ("у меня машина без кондиционера", "У пользователя машина без кондиционера"),
    ("я завтракаю в десять", "Пользователь завтракает в десять"), ("я учусь на вечернем", "Пользователь учится на вечернем отделении"), ("я беру пиццу без грибов", "Пользователь берёт пиццу без грибов"), ("мне нравится тишина по утрам", "Пользователю нравится тишина по утрам"),
    ("моя сестра живёт в Омске", "Сестра пользователя живёт в Омске"), ("я тренируюсь по вторникам", "Пользователь тренируется по вторникам"), ("я не беру трубку до девяти", "Пользователь не берёт трубку до девяти"),
]


def facts(_):
    said, fact = R.choice(FACTS)
    return [("user", R.choice(["запомни: {}", "{}, запомни", "запомни, пожалуйста, {}", "на будущее: {}", "учти, {}", "знай, что {}", "имей в виду, что {}"]).format(said)), did("memory_save", {"text": fact}, ok("Готово")), ("say", R.choice(["Запомнил.", "Учту.", "Хорошо, запомнил."]))], [], None


def spare(now):
    day = R.choice([0, 1, 1, 1, 2])
    date = now.date() + dt.timedelta(days=day)
    said = ["сегодня", "завтра", "послезавтра"][day]
    h = R.choice([9, 10, 13, 15, 18])
    n = R.choice([1, 2])
    rows = [f"{h:02}:00-{h + n:02}:00"] + (["20:00-21:00"] if h < 18 and R.random() < 0.5 else [])
    till = {10: "десяти", 11: "одиннадцати", 12: "двенадцати", 14: "двух", 15: "трёх", 16: "четырёх", 17: "пяти", 19: "семи", 20: "восьми"}[h + n]
    start = {9: "девяти", 10: "десяти", 13: "часа", 15: "трёх", 18: "шести"}[h]
    ans = f"{cap(said)} свободно с {start} до {till}" + (" и ещё вечером, с восьми до девяти." if len(rows) > 1 else ".")
    return [("user", R.choice([f"когда {said} есть свободное время", f"когда у меня {said} окно", f"во сколько я {said} свободен", f"{said} есть свободные часы?", f"найди мне {said} свободный час", f"где {said} свободное место в расписании", f"когда {said} можно назначить встречу", f"есть у меня {said} время на спорт?"])),
            did("calendar_manage", {"action": "free", "date": str(date)}, ok("Свободное время на 1 дн.", days=[{"date": str(date), "free": rows, "events": []}])), ("say", ans)], [], None


HUNDREDS = "_ сто двести триста четыреста пятьсот шестьсот семьсот восемьсот девятьсот".split()


def spell(n):
    if n < 0:
        return "минус " + spell(-n)
    if n < 100:
        return words(n)
    if n < 1000:
        return HUNDREDS[n // 100] + (" " + words(n % 100) if n % 100 else "")
    t = n // 1000
    thousand = f"{spell(t)[:-4] + 'одна' if t % 10 == 1 and t % 100 != 11 else re.sub('два$', 'две', spell(t))} {plural(t, 'тысяча', 'тысячи', 'тысяч')}"
    return thousand.replace("одна тысяча", "тысяча" if t == 1 else "одна тысяча") + (" " + spell(n % 1000) if n % 1000 else "")


def counting(_):
    """The way is said with the answer: that is how a small model gets it right."""
    k = R.randrange(6)
    digits = R.random() < 0.3
    w = str if digits else spell
    if k in (0, 1):
        a, b = R.randint(11, 49), R.randint(3, 9)
        tens, ones = a // 10 * 10, a % 10
        said, r = f"{w(a)} умножить на {w(b)}", a * b
        way = f"{cap(spell(tens))} на {spell(b)} — {spell(tens * b)}, плюс {spell(ones * b)}, всего {spell(r)}." if ones else f"{cap(spell(r))}."
        said = R.choice([said, f"{w(a)} на {w(b)}"])
    elif k == 2:
        a, b = R.randint(15, 480), R.randint(11, 390)
        said, r = f"{w(a)} плюс {w(b)}", a + b
        way = cap(spell(r)) + "."
    elif k == 3:
        b, r = R.randint(11, 200), R.randint(5, 500)
        said, way = f"{w(r + b)} минус {w(b)}", cap(spell(r)) + "."
    elif k == 4:
        b, r = R.randint(2, 12), R.randint(3, 60)
        said, way = f"{w(r * b)} разделить на {w(b)}", cap(spell(r)) + "."
    else:
        p, n = R.choice([10, 20, 25, 50, 5, 15]), R.choice(range(100, 2001, 100))
        r = p * n // 100
        said = f"{w(p)} процентов от {n}"
        way = f"{cap(spell(r))}."
    return [("user", R.choice(["сколько будет ", "посчитай ", "", "сколько будет, если ", "реши: "]).replace(", если", "") + said + ("?" if R.random() < 0.3 else "")), ("say", way.replace(" — ", ", это "))], [], None


def which(_):
    """The program or its site."""
    said, name, site, url = R.choice([("фигму", "figma", "сайт фигмы", "https://figma.com"), ("телеграм", "телеграм", "телеграм в браузере", "https://web.telegram.org"), ("спотифай", "spotify", "спотифай в браузере", "https://open.spotify.com"),
                                      ("дискорд", "discord", "дискорд в браузере", "https://discord.com/app"), ("ноушен", "notion", "сайт ноушена", "https://notion.so")])
    if R.random() < 0.6:
        return [("user", R.choice([f"открой {said}", f"открой приложение {said}", f"открой {said}, именно программу", f"запусти {said} на компьютере", f"открой {said}, не в браузере"])), did("app_launch", {"query": name}, ok(f"{cap(name)}: окно открыто", verified=True)), ("say", "Открыл.")], [], None
    return [("user", R.choice([f"открой {site}", f"зайди на {site}" if site.startswith("сайт") else f"открой мне {site}"])), did("open_target", {"target": url}, ok("Открыто")), ("say", "Открыл.")], [], None


def both(now):
    """Work in a program and an ordinary command in one breath."""
    n, note = R.choice(range(10, 81, 5)), R.choice(NOTES)
    who, person = R.choice(PEOPLE)
    where, app = R.choice(MESSENGERS)
    t = R.choice(MESSAGES)
    wrote = ran(['open "Блокнот"', f"type {q(cap(note))}"], ("*Безымянный – Блокнот", "notepad.exe"), notes=["Блокнот: окно открыто", "в поле есть"])
    sent = ran([f"open {q(app)}", f'type "Поиск" {q(person)}', f"press {q(person)}", f'type "Сообщение" {q(cap(t))}', "key enter"], (person, app.lower() + ".exe"))
    m = R.choice([10, 15, 20, 30])
    quiet = ("system_volume", {"action": "set", "percent": n}, ok(f"Громкость {n}%", volume=n))
    timer = ("reminder_create", {"kind": "timer", "in_seconds": m * 60}, ok("Готово"))
    h, hs = R.choice(list(HOURS.items()))
    return R.choice([
        ([("user", f"сделай громкость {D.num(n)} и напиши {who} {where} {t}"), ("do", [quiet] + sent[1]), ("say", "Звук поправил, сообщение ушло.")], [], None),
        ([("user", f"запиши в блокнот {note} и поставь таймер на {D.num(m)} минут"), ("do", wrote[1] + [timer]), ("say", "Записал и засёк.")], [], None),
        ([("user", f"напиши {who} {where} {t}, а потом напомни мне завтра в {hs} перезвонить"), ("do", sent[1] + [("reminder_create", {"kind": "reminder", "at_local": f"{now.date() + dt.timedelta(days=1)} {h:02}:00", "text": "Перезвонить"}, ok("Готово"))]), ("say", "Отправил, завтра напомню.")], [], None),
        ([("user", f"открой блокнот, напиши {note} и сохрани на рабочий стол как заметка"), ran(['open "Блокнот"', f"type {q(cap(note))}", "key ctrl+s", 'type "Имя файла" "C:/Users/User/Desktop/заметка"', 'press "Сохранить"'], ("заметка.txt – Блокнот", "notepad.exe")), ("say", "Записал и сохранил на рабочий стол.")], [], None),
        ([("user", f"напиши в блокноте {note}, потом сверни его"), wrote, did("window_action", {"action": "minimize", "query": "блокнот"}, ok("«Блокнот» свёрнуто")), ("say", "Записал и свернул.")], [], None),
    ])


KINDS_OF = [(1150, drawing), (420, takeover), (380, slurred), (300, keys), (260, another_name), (260, by_place), (320, pushed), (320, broken), (120, stuck), (240, minutes), (200, facts), (140, spare), (420, counting), (70, which), (240, both)]


def rows():
    """The new rows. Requests of the check stay out here as well."""
    out, seen = [], collections.Counter()
    for wanted, kind in KINDS_OF:
        got = tries = 0
        while got < wanted and tries < wanted * 40:
            tries += 1
            now = dt.datetime(2026, R.randint(1, 12), R.randint(1, 28), R.randint(7, 23), R.randint(0, 59))
            steps, memories, front = kind(now)
            made = D.build(now, kind, steps, memories, front=front, exact=kind in (slurred, facts))
            if made is None or seen[made[0]] >= (12 if kind is keys else 4 if kind in (takeover, minutes, spare, which, facts) else 2):
                continue
            seen[made[0]] += 1
            got += 1
            out.append(made[1])
        if got < wanted:
            print(f"{kind.__name__}: only {got} of {wanted}")
    return out
