import gzip
import ipaddress
import re
import struct
import subprocess
import sys

SOURCE, OUT = sys.argv[1], sys.argv[2]

BY_NUMBER = {
    396982: "Google Cloud", 19527: "Google Cloud", 16509: "Amazon Web Services", 14618: "Amazon Web Services",
    36459: "GitHub", 8075: "Microsoft", 32934: "Meta", 54115: "Meta", 63293: "Meta", 13414: "X", 35995: "X",
    2906: "Netflix", 40027: "Netflix", 55095: "Netflix", 399358: "Anthropic", 13335: "Cloudflare", 209242: "Cloudflare",
    54113: "Fastly", 714: "Apple", 6185: "Apple", 2709: "Apple", 8403: "Spotify", 30103: "Zoom",
    62041: "Telegram", 62014: "Telegram", 59930: "Telegram", 44907: "Telegram", 211157: "Telegram",
    15169: "Google", 36040: "YouTube", 43515: "YouTube", 19281: "Quad9", 36692: "OpenDNS",
}
BY_NAME = {"akamai": "Akamai", "fastly": "Fastly", "cloudflare": "Cloudflare", "apple inc": "Apple", "google llc": "Google", "microsoft": "Microsoft", "amazon.com": "Amazon Web Services", "amazon data services": "Amazon Web Services", "facebook": "Meta"}
SUFFIX = re.compile(r"[,\s]+(inc|llc|l\.l\.c|ltd|limited|corp|corporation|co|company|b\.?v|gmbh|s\.?a|s\.?r\.?l|pbc|plc|pty|pvt|private|ag|ab|oy|as|a/s|sas|kg|s\.p\.a|sp\. z o\.o|llp|lp)\.?$", re.I)


def clean(number, text):
    if number in BY_NUMBER:
        return BY_NUMBER[number]
    name = text.split(" - ", 1)[1] if " - " in text else text
    if name == text and " " in text:
        name = text.split(" ", 1)[1]
    low = name.lower()
    for key, friendly in BY_NAME.items():
        if low.startswith(key):
            return friendly
    name = name.strip().strip('"')
    while True:
        short = SUFFIX.sub("", name).rstrip(" ,")
        if short == name or not short:
            break
        name = short
    name = "".join(c for c in name if c.isprintable())[:60].strip()
    return name or text.split(" ")[0]


networks, index, v4, v6 = [], {}, [], []
with gzip.open(SOURCE, "rt", encoding="utf-8", errors="replace") as f:
    for line in f:
        start, end, number, country, text = line.rstrip("\n").split("\t")
        number = int(number)
        if number == 0:
            continue
        country = country if re.fullmatch("[A-Z]{2}", country) else "  "
        key = (number, country)
        if key not in index:
            index[key] = len(networks)
            networks.append((number, country, clean(number, text)))
        a, b = ipaddress.ip_address(start), ipaddress.ip_address(end)
        if a.version != b.version or b < a:
            raise SystemExit("bad range " + line)
        rows = v4 if a.version == 4 else v6
        if rows and rows[-1][2] == index[key] and rows[-1][1] + 1 == int(a):
            rows[-1][1] = int(b)
        else:
            rows.append([int(a), int(b), index[key]])

for rows in (v4, v6):
    rows.sort()
    for x, y in zip(rows, rows[1:]):
        if y[0] <= x[1]:
            raise SystemExit("overlapping ranges")

blob = bytearray(struct.pack("<III", len(networks), len(v4), len(v6)))
for number, country, name in networks:
    raw = name.encode()
    blob += struct.pack("<I2sB", number, country.encode(), len(raw)) + raw
for rows, width in ((v4, 4), (v6, 16)):
    for k in (0, 1):
        for row in rows:
            blob += row[k].to_bytes(width, "big")
    for row in rows:
        blob += struct.pack("<I", row[2])
subprocess.run(["zstd", "-19", "-q", "-f", "-o", OUT], input=bytes(blob), check=True)
print(len(networks), "networks", len(v4), "IPv4 ranges", len(v6), "IPv6 ranges", len(blob), "bytes")
