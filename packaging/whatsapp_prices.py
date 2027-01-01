#!/usr/bin/env python3
"""Writes down what Meta charges for WhatsApp, from the lists on its own pages.

Meta publishes its prices only as files, one for each currency, behind links that run out. It
changes them on the first of January, April, July and October at most, and shows the new ones a
month before. Once new ones are there:

    python3 packaging/whatsapp_prices.py 2027-04-01

writes crates/blank_whatsapp/src/prices/2027-04-01.csv. Name the new file in `LISTS` in
crates/blank_whatsapp/src/prices.rs, and remove the ones that are over.
"""

import csv
import datetime
import decimal
import html
import io
import pathlib
import re
import sys
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from xml.etree import ElementTree

PAGES = "https://developers.facebook.com/documentation/business-messaging/whatsapp/"
FOLDER = pathlib.Path(__file__).parent.parent / "crates/blank_whatsapp/src/prices"
LINK = r'"href":"(https:[^"]+?)","target":null\},"isEagerLoaded":false,"children":\["([A-Z]{3}) %s"\]'
SHEET = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"


def fetch(address):
    if not re.match(r"https://([\w-]+\.)*(facebook\.com|fbcdn\.net)/", address):
        sys.exit("A link leads away from Meta.")
    asked = urllib.request.Request(address, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(asked, timeout=60) as answer:
        return answer.read()


def price(written):
    """A price without the form of a computer: some lists say 9.0E-4."""
    return f"{decimal.Decimal(written):f}"


def rows(file):
    """The rows of a list. Some of the files called CSV are spreadsheets."""
    if not file.startswith(b"PK"):
        return list(csv.reader(io.StringIO(file.decode("utf-8-sig"))))
    book = zipfile.ZipFile(io.BytesIO(file))
    words = ElementTree.fromstring(book.read("xl/sharedStrings.xml"))
    words = ["".join(t.text or "" for t in one.iter(SHEET + "t")) for one in words]
    found = []
    for row in ElementTree.fromstring(book.read("xl/worksheets/sheet1.xml")).iter(SHEET + "row"):
        cells = [(cell.get("t"), cell.findtext(SHEET + "v") or "") for cell in row]
        found.append([words[int(v)] if kind == "s" and v else v for kind, v in cells])
    return found


def lists(page, words):
    """Each list behind a link with these words: its currency, its first day and its rows."""
    links = [link for link in set(re.findall(LINK % words, page)) if ".pdf?" not in link[0]]
    with ThreadPoolExecutor(6) as several:
        files = list(several.map(fetch, [address for address, _ in links]))
    for (_, currency), file in zip(links, files):
        found = rows(file)
        day = re.search(r"effective (\w+ \d+, \d{4})", " ".join(found[0]))
        yield currency, datetime.datetime.strptime(day[1], "%B %d, %Y").date(), found


def regions():
    """The countries of each market, as ISO codes."""
    page = html.unescape(fetch(PAGES + "pricing.md/").decode())
    page = page.split("**Standalone on rate cards**")[1].split("**Other ")[0]
    markets, region = {}, None
    for line in page.splitlines():
        if named := re.search(r"- \*\*(.+?) – \d+ markets", line):
            region = named[1]
        elif country := re.search(r"- (.+?) \(([A-Z]{2})\) - \d", line):
            markets.setdefault(region or country[1], []).append(country[2])
    return markets | {"Other": []}


def main(first):
    page = lambda name: fetch(PAGES + name).decode(errors="replace").replace("\\", "")
    messages, minutes = {}, {}
    for currency, day, found in lists(page("pricing"), r"(?:list rates|rates effective [^\"]+)"):
        if day == first:
            # Market, currency, marketing, utility, authentication, abroad, service.
            messages[currency] = {r[0]: [*r[2:5], r[6]] for r in found if len(r) > 6}
    for currency, day, found in sorted(lists(page("calling/pricing"), "rates"), key=lambda x: x[1]):
        if day <= first:
            minutes[currency] = {r[0]: r[5] for r in found if len(r) > 5 and r[4] == "List rate"}
    if not messages:
        sys.exit(f"Meta shows no prices from {first} on.")
    markets, out = regions(), io.StringIO()
    out.write(f"# What Meta charges from {first} on, in the currency of the account.\n")
    out.write(f"# Written on {datetime.date.today()} by packaging/whatsapp_prices.py from\n")
    out.write(f"# {PAGES}pricing and {PAGES}calling/pricing.\n")
    out.write("# In each field: an offer, an update, a code, a reply, and a minute of a call.\n")
    table, known = csv.writer(out, lineterminator="\n"), sorted(messages)
    table.writerow(["market", "countries", *known])
    for market, countries in markets.items():
        prices = ([*messages[c][market], minutes[c][market]] for c in known)
        fields = (" ".join(map(price, of)) for of in prices)
        table.writerow([market, " ".join(countries), *fields])
    FOLDER.mkdir(exist_ok=True)
    (FOLDER / f"{first}.csv").write_text(out.getvalue())


main(datetime.date.fromisoformat(sys.argv[1]))
