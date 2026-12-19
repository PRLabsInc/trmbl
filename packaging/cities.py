import csv, gzip, ipaddress, struct, sys

NONE = 0xFFFFFFFF
QUANT = 0.1


def read(path):
    points, v4, v6 = {}, [], []
    with gzip.open(path, 'rt', encoding='utf-8') as f:
        for start, end, _, cc, _, city, lat, lon in csv.reader(f):
            if cc == 'ZZ' or len(cc) != 2:
                continue
            key = (round(float(lat) / QUANT), round(float(lon) / QUANT), cc, city)
            i = points.setdefault(key, len(points))
            a, b = ipaddress.ip_address(start), ipaddress.ip_address(end)
            if a.version == 4:
                add(v4, int(a), int(b), i)
            else:
                add(v6, int(a) >> 64, int(b) >> 64, i)
    return points, v4, v6


def add(rows, s, e, i):
    if rows and rows[-1][1] == i and rows[-1][2] >= s - 1:
        rows[-1][2] = max(rows[-1][2], e)
        return
    if rows and rows[-1][2] >= s:
        return
    if rows and rows[-1][2] < s - 1:
        rows.append([rows[-1][2] + 1, NONE, s - 1])
    rows.append([s, i, e])


def varint(n, out):
    while n >= 0x80:
        out.append((n & 0x7F) | 0x80)
        n >>= 7
    out.append(n)


def zigzag(n):
    return (n << 1) ^ (n >> 31)


def ranges(rows, top, out):
    full = list(rows)
    if full and full[-1][2] < top:
        full.append([full[-1][2] + 1, NONE, top])
    varint(len(full), out)
    prev = 0
    for s, i, _ in full:
        varint(s - prev, out)
        varint(0 if i == NONE else i + 1, out)
        prev = s


def write(points, v4, v6, out):
    blob = bytearray(b'TRCITY02')
    varint(len(points), blob)
    for (la, lo, cc, city), _ in sorted(points.items(), key=lambda x: x[1]):
        c = city.encode()[:255]
        varint(zigzag(la), blob)
        varint(zigzag(lo), blob)
        blob += cc.encode()
        varint(len(c), blob)
        blob += c
    ranges(v4, 0xFFFFFFFF, blob)
    ranges(v6, 0xFFFFFFFFFFFFFFFF, blob)
    with open(out, 'wb') as f:
        f.write(blob)


if __name__ == '__main__':
    p, a, b = read(sys.argv[1])
    write(p, a, b, sys.argv[2])
    print(len(p), 'places', len(a), 'IPv4 ranges', len(b), 'IPv6 ranges')
