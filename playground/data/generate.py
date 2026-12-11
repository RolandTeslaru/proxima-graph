"""Writes the playground graph as Parquet files and schema.json, next to this script: the 12 hand-made users first,
then generated ones.

Run: python3 playground/data/generate.py   (needs DuckDB: pip install duckdb)
Same seed every run, so the same graph.
"""

import csv
import tempfile
import json
import random
from datetime import date, timedelta
from pathlib import Path

import duckdb

HERE = Path(__file__).resolve().parent
DATA = HERE
rng = random.Random(7)

NAMES = """ada alba alex amir anja arlo aya bea bram cara cyrus dara dina eli elsa emil enzo esme ezra fay felix
fern gus hana iris ivan jade jai juno kara kian lara leon lina luca luz maja mari max mila milo mina nadia
nico nils noa nora oli omar otto pia quin rae remy rita rosa ruby sami sara sean sena sid sky sofia tara
theo tom uma vera vic wes xia yara yuri zane zara zoe""".split()

CITIES = [  # key, country, population
    ("paris", "France", 2_100_000), ("berlin", "Germany", 3_700_000), ("lisbon", "Portugal", 550_000),
    ("oslo", "Norway", 700_000), ("madrid", "Spain", 3_300_000), ("rome", "Italy", 2_800_000),
    ("vienna", "Austria", 2_000_000), ("prague", "Czechia", 1_300_000), ("warsaw", "Poland", 1_800_000),
    ("dublin", "Ireland", 590_000), ("athens", "Greece", 640_000), ("helsinki", "Finland", 660_000),
    ("riga", "Latvia", 610_000), ("zurich", "Switzerland", 420_000), ("porto", "Portugal", 230_000),
    ("lyon", "France", 520_000),
]

OS = ["ios", "android", "linux", "windows", "macos"]
INDUSTRIES = ["software", "retail", "finance", "health", "energy", "media", "travel"]
TOPICS = ["music", "sport", "tech", "food", "travel", "art", "science", "games"]
CATEGORIES = ["books", "audio", "games", "kitchen", "outdoor", "clothes", "tools"]


def day(start: date, spread_days: int) -> str:
    return (start + timedelta(days=rng.randrange(spread_days))).isoformat()


def write(name: str, header: list[str], rows: list[list]) -> None:
    """`name`'s rows as Parquet (name.csv -> name.parquet), typed by DuckDB from the text: numbers, dates, booleans,
    and empty cells as nulls."""
    with tempfile.NamedTemporaryFile("w", suffix=".csv", newline="", delete=False) as f:
        out = csv.writer(f)
        out.writerow(header)
        out.writerows(rows)

    target = DATA / name.replace(".csv", ".parquet")
    duckdb.sql(f"COPY (SELECT * FROM read_csv('{f.name}', header = true)) TO '{target}' (FORMAT PARQUET)")
    Path(f.name).unlink()


# ---------------------------------------------------------------- nodes

locations = [list(c) for c in CITIES]
location_keys = [c[0] for c in CITIES]

companies = []
for i in range(30):
    key = f"co{i + 1:02d}"
    companies.append([key, rng.choice(INDUSTRIES), day(date(1970, 1, 1), 18_000), rng.choice(location_keys)])
company_keys = [c[0] for c in companies]

# d1–d6 are the hand-made devices; d9 is left out on purpose (kai's dangling key).
devices = [["d1", "ios", "phone"], ["d2", "android", "phone"], ["d3", "ios", "tablet"],
           ["d4", "android", "phone"], ["d5", "linux", "laptop"], ["d6", "ios", "phone"]]
for i in range(7, 160):
    if i == 9:
        continue
    devices.append([f"d{i}", rng.choice(OS), rng.choice(["phone", "tablet", "laptop", "desktop", "watch"])])
device_keys = [d[0] for d in devices]

# The 12 hand-made users keep their values; status, age, device and location as before.
hand_made = [
    ("ana", "active", 24, "d1", "paris"), ("ben", "active", 31, "d1", "paris"),
    ("cleo", "banned", 19, "d2", "berlin"), ("dan", "active", 45, "", "berlin"),
    ("eve", "active", 28, "d3", "lisbon"), ("finn", "inactive", 37, "d3", "lisbon"),
    ("gia", "active", 22, "d4", "paris"), ("hugo", "banned", 52, "d5", "oslo"),
    ("ivy", "active", 33, "d6", "oslo"), ("jon", "inactive", 29, "d4", "berlin"),
    ("kai", "active", 41, "d9", "lisbon"), ("lea", "active", 26, "", ""),
]

users = []
for key, status, age, device, location in hand_made:
    users.append([key, status, age, day(date(2018, 1, 1), 2500), rng.random() < 0.3,
                  round(rng.uniform(0, 100), 1), device, location, rng.choice(company_keys)])

# "star" is a hub: followed by well over 50 users, to see Search Around's cap.
generated = ["star"] + [n for n in NAMES] + [f"{n}2" for n in NAMES] + [f"{n}3" for n in NAMES[:40]]
for key in generated:
    status = rng.choices(["active", "inactive", "banned"], [0.75, 0.18, 0.07])[0]
    device = rng.choice(device_keys) if rng.random() < 0.9 else ""
    location = rng.choice(location_keys) if rng.random() < 0.95 else ""
    company = rng.choice(company_keys) if rng.random() < 0.7 else ""
    users.append([key, status, rng.randint(16, 70), day(date(2016, 1, 1), 3200), rng.random() < 0.25,
                  round(rng.uniform(0, 100), 1), device, location, company])
user_keys = [u[0] for u in users]

posts = []
for i in range(420):
    author = rng.choice(user_keys)
    posts.append([f"p{i + 1:03d}", rng.choice(TOPICS), day(date(2023, 1, 1), 1000), rng.randint(0, 500), author])
post_keys = [p[0] for p in posts]

products = []
for i in range(60):
    products.append([f"pr{i + 1:02d}", rng.choice(CATEGORIES), round(rng.uniform(3, 400), 2), rng.choice(company_keys)])
product_keys = [p[0] for p in products]

purchases = []
for i in range(520):
    purchases.append([f"order{i + 1:03d}", rng.choice(user_keys), rng.choice(product_keys),
                      rng.randint(1, 4), day(date(2024, 1, 1), 700)])

# ---------------------------------------------------------------- links

hand_follows = [("ana", "ben"), ("ben", "cleo"), ("cleo", "ana"), ("dan", "ana"), ("eve", "ana"), ("eve", "finn"),
                ("finn", "gia"), ("gia", "eve"), ("gia", "hugo"), ("hugo", "ivy"), ("ivy", "jon"), ("jon", "kai"),
                ("kai", "eve"), ("cleo", "hugo"), ("lea", "dan"), ("ivy", "lea")]
hand_set = set(hand_made_keys := [h[0] for h in hand_made])

follows = set(hand_follows)
others = [k for k in user_keys if k not in hand_set]
for src in others:
    for dst in rng.sample(user_keys, rng.randint(0, 9)):
        if dst != src and dst not in hand_set:
            follows.add((src, dst))
# Some generated users follow the hand-made ones, but the hand-made users' own follows stay as above.
for dst in hand_made_keys:
    for src in rng.sample(others, rng.randint(1, 4)):
        follows.add((src, dst))
for src in rng.sample(others, 130):
    if src != "star":
        follows.add((src, "star"))

likes = set()
for _ in range(1300):
    likes.add((rng.choice(user_keys), rng.choice(post_keys)))

manages = []
managers = rng.sample(others, 25)
for report in others:
    if report not in managers and rng.random() < 0.8:
        manages.append((rng.choice(managers), report))

seen_at = set()
for d in device_keys:
    for loc in rng.sample(location_keys, rng.randint(1, 3)):
        seen_at.add((d, loc))

# ---------------------------------------------------------------- files

DATA.mkdir(exist_ok=True)
for old in DATA.glob("*.parquet"):
    old.unlink()

write("users.csv", ["nodeId", "status", "age", "joined", "premium", "score", "device_id", "location_id", "company_id"], users)
write("devices.csv", ["nodeId", "os", "model"], devices)
write("locations.csv", ["nodeId", "country", "population"], locations)
write("companies.csv", ["nodeId", "industry", "founded", "location_id"], companies)
write("posts.csv", ["nodeId", "topic", "created", "likes", "author_id"], posts)
write("products.csv", ["nodeId", "category", "price", "maker_id"], products)
write("purchases.csv", ["nodeId", "user_id", "product_id", "quantity", "date"], purchases)
write("follows.csv", ["src", "dst"], sorted(follows))
write("likes.csv", ["user", "post"], sorted(likes))
write("manages.csv", ["manager", "report"], manages)
write("seen_at.csv", ["device", "location"], sorted(seen_at))

schema = {
    "node_types": [
        {"name": "User", "file": "users.parquet", "primary_key": "nodeId",
         "properties": {"status": "string", "age": "integer", "joined": "date", "premium": "boolean",
                        "score": "double", "device_id": "string", "location_id": "string", "company_id": "string"}},
        {"name": "Device", "file": "devices.parquet", "primary_key": "nodeId",
         "properties": {"os": "string", "model": "string"}},
        {"name": "Location", "file": "locations.parquet", "primary_key": "nodeId",
         "properties": {"country": "string", "population": "long"}},
        {"name": "Company", "file": "companies.parquet", "primary_key": "nodeId",
         "properties": {"industry": "string", "founded": "date", "location_id": "string"}},
        {"name": "Post", "file": "posts.parquet", "primary_key": "nodeId",
         "properties": {"topic": "string", "created": "date", "likes": "integer", "author_id": "string"}},
        {"name": "Product", "file": "products.parquet", "primary_key": "nodeId",
         "properties": {"category": "string", "price": "double", "maker_id": "string"}},
        {"name": "Purchase", "file": "purchases.parquet", "primary_key": "nodeId",
         "properties": {"user_id": "string", "product_id": "string", "quantity": "integer", "date": "date"}},
    ],
    "link_types": [
        {"name": "FOLLOWS", "from_type": "User", "to_type": "User",
         "backing": {"dataset": {"file": "follows.parquet", "a": "src", "b": "dst"}}},
        {"name": "MANAGES", "from_type": "User", "to_type": "User",
         "backing": {"dataset": {"file": "manages.parquet", "a": "manager", "b": "report"}}},
        {"name": "USES", "from_type": "User", "to_type": "Device",
         "backing": {"foreign_key": {"side": "a", "property": "device_id"}}},
        {"name": "LIVES_IN", "from_type": "User", "to_type": "Location",
         "backing": {"foreign_key": {"side": "a", "property": "location_id"}}},
        {"name": "WORKS_AT", "from_type": "User", "to_type": "Company",
         "backing": {"foreign_key": {"side": "a", "property": "company_id"}}},
        {"name": "BASED_IN", "from_type": "Company", "to_type": "Location",
         "backing": {"foreign_key": {"side": "a", "property": "location_id"}}},
        {"name": "WROTE", "from_type": "User", "to_type": "Post",
         "backing": {"foreign_key": {"side": "b", "property": "author_id"}}},
        {"name": "LIKES", "from_type": "User", "to_type": "Post",
         "backing": {"dataset": {"file": "likes.parquet", "a": "user", "b": "post"}}},
        {"name": "MADE_BY", "from_type": "Product", "to_type": "Company",
         "backing": {"foreign_key": {"side": "a", "property": "maker_id"}}},
        {"name": "BOUGHT", "from_type": "User", "to_type": "Product",
         "backing": {"object": {"type": "Purchase", "a": "user_id", "b": "product_id"}}},
        {"name": "SEEN_AT", "from_type": "Device", "to_type": "Location",
         "backing": {"dataset": {"file": "seen_at.parquet", "a": "device", "b": "location"}}},
    ],
}
(HERE / "schema.json").write_text(json.dumps(schema, indent=2) + "\n")

print(f"{len(users)} users, {len(devices)} devices, {len(locations)} locations, {len(companies)} companies, "
      f"{len(posts)} posts, {len(products)} products, {len(purchases)} purchases")
print(f"{len(follows)} follows, {len(manages)} manages, {len(likes)} likes, {len(seen_at)} seen_at")
