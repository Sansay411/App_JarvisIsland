"""Simple pictures and layouts as SVG, made by hand from shapes. The trained
model draws in Figma by pasting one of these (see practice.py).

Every thing is drawn on a field of 200 by 200 and put in its place with
`translate` and `scale`, so a new scene is only a question of where."""

COLORS = {
    "красный": "#E5484D", "синий": "#3B82F6", "зелёный": "#30A46C", "жёлтый": "#FFC700", "оранжевый": "#F97316", "фиолетовый": "#8B5CF6",
    "розовый": "#EC4899", "голубой": "#7DD3FC", "чёрный": "#1A1A1A", "белый": "#FFFFFF", "серый": "#9CA3AF", "коричневый": "#8B5E3C",
}


def house(c="#E8B07A", chimney=False):
    pipe = '<rect x="135" y="25" width="18" height="45" fill="#8B5E3C"/>' if chimney else ""
    return f'{pipe}<polygon points="100,15 185,90 15,90" fill="#C0392B"/><rect x="30" y="90" width="140" height="100" fill="{c}"/><rect x="85" y="130" width="32" height="60" fill="#6B4226"/><rect x="45" y="105" width="30" height="30" fill="#BDE3FF"/><rect x="128" y="105" width="30" height="30" fill="#BDE3FF"/>'


def tree(c="#30A46C"):
    return f'<rect x="88" y="120" width="24" height="75" fill="#8B5E3C"/><circle cx="100" cy="75" r="55" fill="{c}"/><circle cx="60" cy="100" r="35" fill="{c}"/><circle cx="140" cy="100" r="35" fill="{c}"/>'


def spruce(c="#1F7A4D", toys=False):
    balls = '<circle cx="85" cy="85" r="6" fill="#E5484D"/><circle cx="118" cy="120" r="6" fill="#FFC700"/><circle cx="75" cy="155" r="6" fill="#3B82F6"/><circle cx="100" cy="14" r="8" fill="#FFC700"/>' if toys else ""
    return f'<rect x="90" y="170" width="20" height="25" fill="#8B5E3C"/><polygon points="100,15 145,75 55,75" fill="{c}"/><polygon points="100,55 160,125 40,125" fill="{c}"/><polygon points="100,95 175,172 25,172" fill="{c}"/>{balls}'


def sun(c="#FFC700"):
    return f'<circle cx="100" cy="100" r="52" fill="{c}"/><path d="M100 8 V28 M100 172 V192 M8 100 H28 M172 100 H192 M35 35 L49 49 M151 151 L165 165 M165 35 L151 49 M49 151 L35 165" stroke="{c}" stroke-width="9"/>'


def cloud(c="#FFFFFF"):
    return f'<circle cx="65" cy="110" r="35" fill="{c}"/><circle cx="105" cy="90" r="45" fill="{c}"/><circle cx="145" cy="112" r="32" fill="{c}"/><rect x="60" y="108" width="90" height="37" rx="18" fill="{c}"/>'


def moon(c="#FFE28A"):
    return f'<path d="M130 20 A85 85 0 1 0 185 150 A70 70 0 0 1 130 20 Z" fill="{c}"/>'


def star(c="#FFC700"):
    return f'<polygon points="100,10 126,72 192,77 142,120 157,185 100,150 43,185 58,120 8,77 74,72" fill="{c}"/>'


def heart(c="#E5484D"):
    return f'<path d="M100 180 L25 100 A42 42 0 0 1 100 50 A42 42 0 0 1 175 100 Z" fill="{c}"/>'


def flower(c="#EC4899"):
    petals = "".join(f'<circle cx="100" cy="35" r="22" fill="{c}" transform="rotate({a} 100 70)"/>' for a in range(0, 360, 60))
    return f'<rect x="96" y="80" width="8" height="110" fill="#30A46C"/><ellipse cx="125" cy="150" rx="25" ry="10" fill="#30A46C"/>{petals}<circle cx="100" cy="70" r="20" fill="#FFC700"/>'


def car(c="#E5484D"):
    return f'<path d="M45 95 L70 55 L135 55 L160 95 Z" fill="{c}"/><rect x="15" y="95" width="170" height="45" rx="12" fill="{c}"/><path d="M60 92 L77 65 L98 65 L98 92 Z" fill="#BDE3FF"/><path d="M106 92 L106 65 L130 65 L146 92 Z" fill="#BDE3FF"/><circle cx="55" cy="142" r="20" fill="#1A1A1A"/><circle cx="145" cy="142" r="20" fill="#1A1A1A"/><circle cx="55" cy="142" r="8" fill="#D1D5DB"/><circle cx="145" cy="142" r="8" fill="#D1D5DB"/>'


def cat(c="#F4A259"):
    return f'<ellipse cx="100" cy="150" rx="50" ry="45" fill="{c}"/><polygon points="55,65 60,15 92,45" fill="{c}"/><polygon points="145,65 140,15 108,45" fill="{c}"/><circle cx="100" cy="80" r="48" fill="{c}"/><circle cx="82" cy="75" r="7" fill="#1A1A1A"/><circle cx="118" cy="75" r="7" fill="#1A1A1A"/><polygon points="94,90 106,90 100,98" fill="#EC4899"/><path d="M85 103 Q100 113 115 103" stroke="#1A1A1A" stroke-width="3" fill="none"/><path d="M145 165 Q190 160 175 110" stroke="{c}" stroke-width="14" fill="none"/>'


def dog(c="#B7794B"):
    return f'<ellipse cx="100" cy="155" rx="52" ry="40" fill="{c}"/><circle cx="100" cy="80" r="50" fill="{c}"/><ellipse cx="50" cy="85" rx="16" ry="38" fill="#7A4A28"/><ellipse cx="150" cy="85" rx="16" ry="38" fill="#7A4A28"/><circle cx="82" cy="72" r="7" fill="#1A1A1A"/><circle cx="118" cy="72" r="7" fill="#1A1A1A"/><ellipse cx="100" cy="100" rx="22" ry="17" fill="#F3E0CC"/><ellipse cx="100" cy="93" rx="9" ry="6" fill="#1A1A1A"/><path d="M90 107 Q100 115 110 107" stroke="#1A1A1A" stroke-width="3" fill="none"/>'


def fish(c="#F97316"):
    return f'<polygon points="140,100 190,60 190,140" fill="{c}"/><ellipse cx="90" cy="100" rx="70" ry="42" fill="{c}"/><circle cx="50" cy="90" r="9" fill="#FFFFFF"/><circle cx="48" cy="90" r="4" fill="#1A1A1A"/><path d="M95 70 Q110 100 95 130" stroke="#FFFFFF" stroke-width="5" fill="none"/>'


def bird(c="#3B82F6"):
    return f'<ellipse cx="100" cy="115" rx="55" ry="38" fill="{c}"/><circle cx="145" cy="80" r="28" fill="{c}"/><polygon points="170,75 195,85 170,92" fill="#F97316"/><circle cx="152" cy="74" r="5" fill="#1A1A1A"/><polygon points="50,110 10,85 15,130" fill="{c}"/><ellipse cx="90" cy="112" rx="30" ry="18" fill="#1E3A8A"/><rect x="90" y="150" width="5" height="25" fill="#F97316"/><rect x="110" y="150" width="5" height="25" fill="#F97316"/>'


def butterfly(c="#8B5CF6"):
    return f'<ellipse cx="60" cy="70" rx="42" ry="38" fill="{c}"/><ellipse cx="140" cy="70" rx="42" ry="38" fill="{c}"/><ellipse cx="68" cy="132" rx="32" ry="30" fill="#EC4899"/><ellipse cx="132" cy="132" rx="32" ry="30" fill="#EC4899"/><rect x="94" y="45" width="12" height="115" rx="6" fill="#1A1A1A"/><path d="M98 47 Q85 20 70 18 M102 47 Q115 20 130 18" stroke="#1A1A1A" stroke-width="4" fill="none"/>'


def person(c="#3B82F6"):
    return f'<circle cx="100" cy="40" r="26" fill="#F5C9A3"/><rect x="72" y="70" width="56" height="65" rx="14" fill="{c}"/><rect x="50" y="74" width="16" height="55" rx="8" fill="#F5C9A3"/><rect x="134" y="74" width="16" height="55" rx="8" fill="#F5C9A3"/><rect x="76" y="132" width="20" height="60" rx="6" fill="#374151"/><rect x="104" y="132" width="20" height="60" rx="6" fill="#374151"/><circle cx="91" cy="38" r="3" fill="#1A1A1A"/><circle cx="109" cy="38" r="3" fill="#1A1A1A"/><path d="M91 49 Q100 56 109 49" stroke="#1A1A1A" stroke-width="2" fill="none"/>'


def smile(c="#FFC700"):
    return f'<circle cx="100" cy="100" r="85" fill="{c}"/><circle cx="70" cy="80" r="11" fill="#1A1A1A"/><circle cx="130" cy="80" r="11" fill="#1A1A1A"/><path d="M58 118 Q100 165 142 118" stroke="#1A1A1A" stroke-width="8" stroke-linecap="round" fill="none"/>'


def snowman(c="#FFFFFF"):
    return f'<circle cx="100" cy="150" r="45" fill="{c}" stroke="#CBD5E1" stroke-width="3"/><circle cx="100" cy="88" r="33" fill="{c}" stroke="#CBD5E1" stroke-width="3"/><circle cx="100" cy="42" r="23" fill="{c}" stroke="#CBD5E1" stroke-width="3"/><rect x="82" y="2" width="36" height="20" fill="#1A1A1A"/><circle cx="92" cy="38" r="3" fill="#1A1A1A"/><circle cx="108" cy="38" r="3" fill="#1A1A1A"/><polygon points="100,44 124,49 100,51" fill="#F97316"/><circle cx="100" cy="80" r="4" fill="#1A1A1A"/><circle cx="100" cy="97" r="4" fill="#1A1A1A"/>'


def boat(c="#8B5E3C"):
    return f'<rect x="96" y="25" width="7" height="105" fill="#6B4226"/><polygon points="106,30 165,115 106,115" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="2"/><polygon points="92,45 45,115 92,115" fill="#E5484D"/><path d="M20 130 L180 130 L150 170 L50 170 Z" fill="{c}"/>'


def rocket(c="#E5E7EB"):
    return f'<path d="M100 10 Q140 55 135 130 L65 130 Q60 55 100 10 Z" fill="{c}"/><circle cx="100" cy="75" r="16" fill="#3B82F6"/><polygon points="65,95 35,145 65,135" fill="#E5484D"/><polygon points="135,95 165,145 135,135" fill="#E5484D"/><polygon points="80,132 120,132 100,185" fill="#F97316"/>'


def mountain(c="#64748B"):
    return f'<polygon points="80,30 160,180 0,180" fill="{c}"/><polygon points="140,70 200,180 80,180" fill="#475569"/><polygon points="80,30 101,70 88,64 78,76 60,67" fill="#FFFFFF"/>'


def mushroom(c="#E5484D"):
    return f'<path d="M80 105 L120 105 L128 185 L72 185 Z" fill="#F3E0CC"/><path d="M20 110 A80 80 0 0 1 180 110 Z" fill="{c}"/><circle cx="70" cy="75" r="11" fill="#FFFFFF"/><circle cx="115" cy="60" r="13" fill="#FFFFFF"/><circle cx="145" cy="90" r="9" fill="#FFFFFF"/>'


def apple(c="#E5484D"):
    return f'<circle cx="75" cy="115" r="48" fill="{c}"/><circle cx="125" cy="115" r="48" fill="{c}"/><rect x="96" y="35" width="8" height="40" rx="4" fill="#6B4226"/><ellipse cx="128" cy="48" rx="25" ry="11" fill="#30A46C" transform="rotate(-20 128 48)"/>'


def cup(c="#3B82F6"):
    return f'<path d="M145 85 A28 28 0 0 1 145 140" stroke="{c}" stroke-width="12" fill="none"/><rect x="45" y="75" width="100" height="90" rx="14" fill="{c}"/><ellipse cx="95" cy="78" rx="46" ry="9" fill="#6B4226"/><path d="M75 55 Q65 40 75 25 M110 55 Q100 40 110 25" stroke="#9CA3AF" stroke-width="5" fill="none"/>'


def balloon(c="#E5484D"):
    return f'<ellipse cx="100" cy="75" rx="52" ry="62" fill="{c}"/><polygon points="100,134 90,150 110,150" fill="{c}"/><path d="M100 150 Q85 170 100 195" stroke="#6B7280" stroke-width="3" fill="none"/><ellipse cx="80" cy="52" rx="10" ry="16" fill="#FFFFFF" fill-opacity="0.5"/>'


def cake(c="#F9A8D4"):
    return f'<rect x="30" y="110" width="140" height="70" rx="10" fill="#8B5E3C"/><rect x="30" y="100" width="140" height="30" rx="12" fill="{c}"/><rect x="65" y="60" width="9" height="40" fill="#3B82F6"/><rect x="96" y="60" width="9" height="40" fill="#30A46C"/><rect x="127" y="60" width="9" height="40" fill="#8B5CF6"/><circle cx="69" cy="52" r="7" fill="#F97316"/><circle cx="100" cy="52" r="7" fill="#F97316"/><circle cx="131" cy="52" r="7" fill="#F97316"/>'


def gift(c="#8B5CF6"):
    return f'<rect x="30" y="80" width="140" height="105" rx="6" fill="{c}"/><rect x="20" y="60" width="160" height="30" rx="6" fill="{c}"/><rect x="90" y="60" width="20" height="125" fill="#FFC700"/><ellipse cx="75" cy="45" rx="25" ry="14" fill="#FFC700"/><ellipse cx="125" cy="45" rx="25" ry="14" fill="#FFC700"/>'


def robot(c="#9CA3AF"):
    return f'<rect x="96" y="10" width="8" height="25" fill="{c}"/><circle cx="100" cy="10" r="8" fill="#E5484D"/><rect x="55" y="35" width="90" height="65" rx="12" fill="{c}"/><circle cx="80" cy="62" r="10" fill="#7DD3FC"/><circle cx="120" cy="62" r="10" fill="#7DD3FC"/><rect x="80" y="82" width="40" height="7" fill="#1A1A1A"/><rect x="60" y="108" width="80" height="60" rx="8" fill="#6B7280"/><rect x="35" y="110" width="16" height="50" rx="8" fill="{c}"/><rect x="149" y="110" width="16" height="50" rx="8" fill="{c}"/><rect x="70" y="170" width="20" height="25" fill="{c}"/><rect x="110" y="170" width="20" height="25" fill="{c}"/>'


def phone(c="#1A1A1A"):
    return f'<rect x="55" y="10" width="90" height="180" rx="16" fill="{c}"/><rect x="62" y="28" width="76" height="140" rx="4" fill="#7DD3FC"/><circle cx="100" cy="179" r="6" fill="#6B7280"/>'


def laptop(c="#374151"):
    return f'<rect x="35" y="40" width="130" height="90" rx="8" fill="{c}"/><rect x="43" y="48" width="114" height="74" fill="#7DD3FC"/><path d="M15 135 L185 135 L175 155 L25 155 Z" fill="#9CA3AF"/>'


def bulb(c="#FFC700"):
    return f'<circle cx="100" cy="80" r="58" fill="{c}"/><rect x="78" y="132" width="44" height="14" fill="#9CA3AF"/><rect x="78" y="149" width="44" height="12" fill="#6B7280"/><rect x="88" y="164" width="24" height="10" rx="5" fill="#374151"/><path d="M82 85 L92 105 L108 105 L118 85" stroke="#F97316" stroke-width="5" fill="none"/>'


def clock(c="#3B82F6"):
    return f'<circle cx="100" cy="100" r="85" fill="{c}"/><circle cx="100" cy="100" r="72" fill="#FFFFFF"/><rect x="96" y="50" width="8" height="54" rx="4" fill="#1A1A1A"/><rect x="97" y="96" width="42" height="7" rx="3" fill="#1A1A1A"/><circle cx="100" cy="100" r="7" fill="#E5484D"/>'


def crown(c="#FFC700"):
    return f'<polygon points="25,150 15,60 60,100 100,35 140,100 185,60 175,150" fill="{c}"/><rect x="25" y="150" width="150" height="22" fill="#F59E0B"/><circle cx="100" cy="125" r="10" fill="#E5484D"/><circle cx="60" cy="130" r="7" fill="#3B82F6"/><circle cx="140" cy="130" r="7" fill="#3B82F6"/>'


def umbrella(c="#E5484D"):
    return f'<path d="M15 100 A85 85 0 0 1 185 100 Z" fill="{c}"/><path d="M100 98 L100 165 A14 14 0 0 1 72 165" stroke="#6B4226" stroke-width="7" fill="none"/>'


def flag(c="#3B82F6"):
    return f'<rect x="40" y="15" width="8" height="175" fill="#6B7280"/><rect x="48" y="20" width="125" height="28" fill="#FFFFFF" stroke="#E5E7EB"/><rect x="48" y="48" width="125" height="28" fill="{c}"/><rect x="48" y="76" width="125" height="28" fill="#E5484D"/>'


def fence(c="#D6A56C"):
    return "".join(f'<polygon points="{x},70 {x + 12},50 {x + 24},70 {x + 24},185 {x},185" fill="{c}"/>' for x in (10, 50, 90, 130, 170)) + f'<rect x="0" y="90" width="200" height="12" fill="{c}"/><rect x="0" y="145" width="200" height="12" fill="{c}"/>'


# name of the layer, what to say after «нарисуй», the drawing, may its colour change
THINGS = [
    ("Дом", ["домик", "дом"], house, "m"), ("Дерево", ["дерево"], tree, "n"), ("Ёлка", ["ёлку", "ёлочку"], spruce, "f"), ("Солнце", ["солнце", "солнышко"], sun, "n"),
    ("Облако", ["облако"], cloud, "n"), ("Луна", ["луну", "месяц"], moon, "f"), ("Звезда", ["звезду", "звёздочку"], star, "f"), ("Сердце", ["сердце", "сердечко"], heart, "n"),
    ("Цветок", ["цветок", "цветочек"], flower, "m"), ("Машина", ["машину", "машинку"], car, "f"), ("Кот", ["кота", "котика", "кошку"], cat, "a"), ("Собака", ["собаку", "собачку"], dog, "f"),
    ("Рыба", ["рыбу", "рыбку"], fish, "f"), ("Птица", ["птицу", "птичку"], bird, "f"), ("Бабочка", ["бабочку"], butterfly, "f"), ("Человек", ["человека", "человечка"], person, "a"),
    ("Смайлик", ["смайлик", "весёлую рожицу"], smile, "m"), ("Снеговик", ["снеговика"], snowman, ""), ("Кораблик", ["кораблик", "корабль"], boat, "m"), ("Ракета", ["ракету"], rocket, "f"),
    ("Горы", ["горы", "гору"], mountain, ""), ("Гриб", ["гриб", "мухомор"], mushroom, "m"), ("Яблоко", ["яблоко"], apple, "n"), ("Чашка", ["чашку", "чашку кофе"], cup, "f"),
    ("Шарик", ["воздушный шарик", "шарик"], balloon, ""), ("Торт", ["торт", "тортик"], cake, "m"), ("Подарок", ["подарок"], gift, "m"), ("Робот", ["робота"], robot, "a"),
    ("Телефон", ["телефон"], phone, "m"), ("Ноутбук", ["ноутбук"], laptop, "m"), ("Лампочка", ["лампочку"], bulb, "f"), ("Часы", ["часы"], clock, ""),
    ("Корона", ["корону"], crown, "f"), ("Зонт", ["зонт", "зонтик"], umbrella, "m"), ("Флаг", ["флаг"], flag, ""), ("Забор", ["забор", "заборчик"], fence, "m"),
]
# «красную машину», «красный дом», «красное сердце», «красного кота»
ENDING = {"f": ("ую", "юю"), "m": ("ый", "ий"), "n": ("ое", "ее"), "a": ("ого", "его")}


def painted(color, kind):
    if color == "голубой":
        return {"f": "голубую", "m": "голубой", "n": "голубое", "a": "голубого"}[kind]
    if color == "синий":
        return "син" + ENDING[kind][1]
    return color[:-2] + ({"a": "ого", "m": color[-2:], "f": "ую", "n": "ое"}[kind])


def svg(w, h, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{body}</svg>'


def put(name, inner, x, y, scale=1):
    size = f" scale({scale})" if scale != 1 else ""
    return f'<g id="{name}" transform="translate({x} {y}){size}">{inner}</g>'


def alone(name, inner):
    return svg(600, 600, '<rect width="600" height="600" fill="#F3F6FB"/>' + put(name, inner, 100, 100, 2))


def row(name, inner, n):
    step = 220
    return svg(40 + step * n, 280, f'<rect width="{40 + step * n}" height="280" fill="#F3F6FB"/>' + "".join(put(f"{name} {i + 1}", inner, 30 + step * i, 40) for i in range(n)))


def scene(parts, night=False):
    """Things on the ground stand in a row, things of the sky hang above."""
    sky, ground = ("#1E2A4A", "#25523B") if night else ("#CFE9FC", "#8BC98B")
    body = f'<rect id="Небо" width="1000" height="600" fill="{sky}"/><rect id="Земля" y="440" width="1000" height="160" fill="{ground}"/>'
    up = [p for p in parts if p[0] in SKY]
    down = [p for p in parts if p[0] not in SKY]
    for i, (name, inner) in enumerate(up):
        body += put(name, inner, 700 - 280 * i, 30, 0.8)
    for i, (name, inner) in enumerate(down):
        body += put(name, inner, 80 + 310 * i, 190, 1.5)
    return svg(1000, 600, body)


SKY = {"Солнце", "Облако", "Луна", "Звезда", "Птица", "Шарик", "Ракета"}


def text(x, y, size, words, fill="#1A1A1A", weight=None, middle=False):
    more = (f' font-weight="{weight}"' if weight else "") + (' text-anchor="middle"' if middle else "")
    return f'<text x="{x}" y="{y}" font-family="Inter" font-size="{size}"{more} fill="{fill}">{words}</text>'


def button(words, c="#FFC700", ink="#1A1A1A"):
    w = 80 + 14 * len(words)
    return svg(w, 60, f'<g id="Кнопка"><rect width="{w}" height="60" rx="16" fill="{c}"/>{text(w // 2, 38, 20, words, ink, 600, True)}</g>')


def product(title, price, words, c="#FFC700", ink="#1A1A1A"):
    return svg(320, 420, f'<rect width="320" height="420" rx="24" fill="#FFFFFF" stroke="#E5E7EB"/><g id="Фото"><rect x="16" y="16" width="288" height="200" rx="16" fill="#EEF2F7"/><circle cx="160" cy="116" r="50" fill="{c}" fill-opacity="0.5"/></g>{text(24, 258, 22, title, weight=600)}{text(24, 294, 20, price, "#6B7280")}<g id="Кнопка"><rect x="16" y="340" width="288" height="56" rx="14" fill="{c}"/>{text(160, 375, 18, words, ink, 600, True)}</g>')


def login(title="Вход", c="#3B82F6", ink="#FFFFFF"):
    field = lambda y, name: f'<g id="{name}"><rect x="32" y="{y}" width="336" height="52" rx="12" fill="#F3F4F6"/>{text(48, y + 32, 16, name, "#9CA3AF")}</g>'
    return svg(400, 380, f'<rect width="400" height="380" rx="24" fill="#FFFFFF" stroke="#E5E7EB"/>{text(32, 68, 30, title, weight=700)}{field(100, "Почта")}{field(168, "Пароль")}<g id="Кнопка"><rect x="32" y="250" width="336" height="56" rx="14" fill="{c}"/>{text(200, 285, 18, "Войти", ink, 600, True)}</g>{text(200, 345, 15, "Забыли пароль?", "#6B7280", None, True)}')


def visit(name, job, c="#FFC700"):
    return svg(540, 300, f'<rect width="540" height="300" rx="20" fill="#FFFFFF" stroke="#E5E7EB"/><rect width="24" height="300" fill="{c}"/>{text(64, 120, 36, name, weight=700)}{text(64, 158, 20, job, "#6B7280")}{text(64, 230, 18, "name@example.com")}{text(64, 258, 18, "+7 700 000 00 00")}')


def banner(title, under, words, c="#1A1A1A", ink="#FFFFFF"):
    return svg(1200, 400, f'<rect width="1200" height="400" rx="32" fill="{c}"/>{text(80, 160, 64, title, ink, 700)}{text(80, 215, 26, under, ink)}<g id="Кнопка"><rect x="80" y="260" width="240" height="68" rx="18" fill="#FFC700"/>{text(200, 302, 22, words, "#1A1A1A", 600, True)}</g><circle cx="980" cy="200" r="120" fill="#FFC700"/>')


def profile(name, job, c="#8B5CF6"):
    return svg(320, 360, f'<rect width="320" height="360" rx="24" fill="#FFFFFF" stroke="#E5E7EB"/><rect width="320" height="110" rx="24" fill="{c}"/><circle cx="160" cy="110" r="50" fill="#E5E7EB" stroke="#FFFFFF" stroke-width="6"/>{text(160, 205, 24, name, "#1A1A1A", 700, True)}{text(160, 235, 16, job, "#6B7280", None, True)}<g id="Кнопка"><rect x="60" y="275" width="200" height="50" rx="14" fill="{c}"/>{text(160, 306, 16, "Написать", "#FFFFFF", 600, True)}</g>')


def screen(title, items, c="#3B82F6"):
    rows = "".join(f'<g id="{t}"><rect x="20" y="{130 + 84 * i}" width="350" height="70" rx="16" fill="#FFFFFF"/><circle cx="58" cy="{165 + 84 * i}" r="18" fill="{c}"/>{text(92, 171 + 84 * i, 18, t)}</g>' for i, t in enumerate(items))
    return svg(390, 844, f'<rect width="390" height="844" rx="40" fill="#F3F4F6"/>{text(24, 92, 32, title, weight=700)}{rows}<g id="Кнопка"><rect x="20" y="750" width="350" height="60" rx="18" fill="{c}"/>{text(195, 787, 18, "Добавить", "#FFFFFF", 600, True)}</g>')


def logo(letter, name, c="#FFC700"):
    return svg(520, 200, f'<rect x="20" y="30" width="140" height="140" rx="36" fill="{c}"/>{text(90, 130, 84, letter, "#1A1A1A", 800, True)}{text(190, 122, 60, name, "#1A1A1A", 700)}')
