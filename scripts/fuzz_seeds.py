#!/usr/bin/env python3
"""Write the seed corpus of the fuzz targets from the synthetic fixtures (REAS-TEST-003).

    python3 scripts/fuzz_seeds.py            write fuzz/seeds/<target>/<name>
    python3 scripts/fuzz_seeds.py --check    fail when the committed seeds are not what this
                                             script writes: a seed that was edited by hand, a
                                             seed that is missing, a file that is not a seed

The seeds are derived files (docs/reference/files.md): change this script or a synthetic
fixture and run the script; do not edit a seed. Each target has at least one seed that its
reader accepts. Every value in a seed is made up: the person of the synthetic receipts, with a
reserved mail domain, a phone number of the range for fiction and an invented street.

The bytes are the same on every machine: the archive is put together here byte by byte, with
its entries in deflate blocks of the stored kind, so no compression library decides them.
"""
from __future__ import annotations

import base64
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SEEDS = ROOT / "fuzz" / "seeds"
SYNTHETIC = ROOT / "tests" / "fixtures" / "synthetic" / "input" / "freshdirect"
TARGETS = ("takeout", "mime", "classify", "receipt", "pack", "gmail_json", "recipe_page")

RECEIPT_SUBJECT = "Your FreshDirect order is in the works! Here's your receipt"


def mail(html: str, message_id: str = "r1@mail.example", sender: str = "FreshDirect <service@freshdirect.com>",
         date: str | None = "Tue, 3 Mar 2026 06:15:00 -0500") -> bytes:
    """One mail with an HTML body, as the import tests build it."""
    headers = [
        f"From: {sender}",
        "To: pat.example@example.com",
        f"Subject: {RECEIPT_SUBJECT}",
    ]
    if date is not None:
        headers.append(f"Date: {date}")
    headers += [
        f"Message-ID: <{message_id}>",
        "Authentication-Results: mx.google.com; dkim=pass header.i=@freshdirect.com",
        "Content-Type: text/html; charset=utf-8",
    ]
    return ("\r\n".join(headers) + "\r\n\r\n" + html).encode("utf-8")


def multipart() -> bytes:
    """A mail of two parts, text first, as a mail client writes it."""
    boundary = "seed-boundary"
    lines = [
        "From: FreshDirect <service@freshdirect.com>",
        "To: Pat Example <pat.example@example.com>",
        "Subject: Your order for Tuesday",
        "Date: Tue, 3 Mar 2026 06:15:00 -0500",
        "Message-ID: <multi@mail.example>",
        "MIME-Version: 1.0",
        f'Content-Type: multipart/alternative; boundary="{boundary}"',
        "",
        f"--{boundary}",
        "Content-Type: text/plain; charset=utf-8",
        "",
        "Hi Pat, your order 12345678901 arrives Tuesday, March 3, 2026.",
        f"--{boundary}",
        "Content-Type: text/html; charset=utf-8",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "<html><body><p>Hi Pat, your order <b>12345678901</b> arrives=20Tuesday.</p></body></html>",
        f"--{boundary}--",
        "",
    ]
    return "\r\n".join(lines).encode("utf-8")


def mailbox(messages: list[bytes]) -> bytes:
    """A mailbox file: each message after a line that starts with `From `."""
    out = b""
    for number, message in enumerate(messages):
        out += f"From sender{number}@mail.example Tue Mar  3 06:15:00 2026\r\n".encode()
        out += message + b"\r\n\r\n"
    return out


def stored_deflate(data: bytes) -> bytes:
    """`data` as a deflate stream of stored blocks: valid for any reader, and the same bytes
    with every compression library."""
    out = b""
    blocks = [data[i:i + 0xFFFF] for i in range(0, len(data), 0xFFFF)] or [b""]
    for index, block in enumerate(blocks):
        last = 1 if index == len(blocks) - 1 else 0
        out += struct.pack("<BHH", last, len(block), len(block) ^ 0xFFFF) + block
    return out


def archive(entries: list[tuple[str, bytes]]) -> bytes:
    """A zip archive of the entries, each with the deflate method, with fixed dates."""
    local = b""
    central = b""
    for name, data in entries:
        raw_name = name.encode("utf-8")
        packed = stored_deflate(data)
        crc = zlib.crc32(data) & 0xFFFFFFFF
        offset = len(local)
        # version 2.0, no flags, method 8 (deflate), time 0, date 1980-01-01
        common = struct.pack("<HHHHHIII", 20, 0, 8, 0, 0x21, crc, len(packed), len(data))
        local += b"PK\x03\x04" + common + struct.pack("<HH", len(raw_name), 0) + raw_name + packed
        central += (b"PK\x01\x02" + struct.pack("<H", 20) + common
                    + struct.pack("<HHHHHII", len(raw_name), 0, 0, 0, 0, 0, offset) + raw_name)
    end = b"PK\x05\x06" + struct.pack("<HHHHIIH", 0, 0, len(entries), len(entries), len(central), len(local), 0)
    return local + central + end


def seeds() -> dict[str, bytes]:
    """Every seed, by its path below fuzz/seeds/."""
    basic = (SYNTHETIC / "2026" / "receipt-basic.html").read_text(encoding="utf-8")
    two_stores = (SYNTHETIC / "2024" / "receipt-two-stores.html").read_text(encoding="utf-8")
    receipt_mail = mail(basic)
    small_mail = mail("<p>Order 12345678902</p>", message_id="r2@mail.example")
    one_mailbox = mailbox([small_mail, mail("<p>Order 12345678903</p>", message_id="r3@mail.example")])
    raw = base64.urlsafe_b64encode(small_mail).decode("ascii")
    out = {
        # The Takeout reader: a mailbox file, an archive with a mailbox, an archive without one.
        "takeout/mailbox-two-messages": one_mailbox,
        "takeout/archive-one-mailbox": archive([
            ("Takeout/Mail/readme.txt", b"an export of mail\n"),
            ("Takeout/Mail/FreshDirect.mbox", one_mailbox),
        ]),
        "takeout/archive-no-mailbox": archive([("Takeout/Mail/readme.txt", b"no mail here\n")]),
        # The reader of one mail.
        "mime/receipt": receipt_mail,
        "mime/two-parts": multipart(),
        "mime/other-sender": mail("<p>hello</p>", sender="Someone <someone@mail.example>"),
        "mime/no-date": mail("<p>Order 12345678904</p>", message_id="r4@mail.example", date=None),
        "mime/key-with-a-term": mail("<p>x</p>", message_id="pat.example@example.com"),
        # Three keys that the check of a short text did not refuse before 2026-11-21.
        "mime/key-with-a-phone-in-a-longer-number": mail("<p>x</p>", message_id="r21255501991@mail.example"),
        "mime/key-with-a-percent-sign-before-a-phone": mail("<p>x</p>", message_id="x%2125550199@mail.example"),
        "mime/key-with-a-term-in-brackets": mail("<p>x</p>", message_id="a<pat.example@example.com>b@mail.example"),
        # Three mails that the store refused before 2026-11-21: a key above its limit, and a
        # NUL character in the header and in the body.
        "mime/key-longer-than-its-limit": mail("<p>x</p>", message_id="k" * 999 + "@mail.example"),
        "mime/key-with-a-nul-character": mail("<p>x</p>", message_id="r5\x00@mail.example"),
        "mime/body-with-a-nul-character": mail("<p>Order\x00 12345678905 &#0;</p>", message_id="r6@mail.example"),
        # The classifier: a subject, an address, and headers of results, one in a line.
        "classify/freshdirect-receipt": (
            f"{RECEIPT_SUBJECT}\nservice@freshdirect.com\n"
            "mx.google.com; dkim=pass header.i=@freshdirect.com; spf=pass\n"
        ).encode(),
        "classify/doordash-updated": (
            "Your order was updated\nNo-Reply@DoorDash.com \n"
            "mx.google.com;\n dkim=pass header.d=doordash.com\nother.example; dkim=pass header.d=doordash.com\n"
        ).encode(),
        "classify/no-pass": b"Thanks for your order\norders@eat.seamless.com\nmx.google.com; dkim=fail header.i=@seamless.com\n",
        # The receipt parser: the two synthetic receipts.
        "receipt/basic-2026": basic.encode("utf-8"),
        "receipt/two-stores-2024": two_stores.encode("utf-8"),
        # A product name above the limit of an alias key: a row that the parser does not read.
        "receipt/name-longer-than-its-limit": basic.replace("Beefsteak Tomatoes, Large", "tomato " * 150).encode("utf-8"),
        # The parser of the order mail of Weee reads the same page (ADR 0041): a made-up
        # order in the design with a table, and one in the design with a line for the name
        # and a line for the quantity and the price, below offers that are no items.
        "receipt/weee-table-2022": (
            "<html><body><p>Hi Pat (1234567) ,</p><h2>Order Number # 12345678</h2>"
            "<table><tr><td>Amount paid</td><td>$19.28</td></tr>"
            "<tr><td>Order date</td><td>2022-11-15</td></tr>"
            "<tr><td>Delivery date</td><td>2022-11-17</td></tr>"
            "<tr><td>Delivery window</td><td>3:00 PM - 9:00 PM</td></tr></table><h2>Items</h2>"
            "<table><tr><th>Ordered items</th><th>Quantity</th><th>Price</th></tr>"
            "<tr><td>Jasmine Rice 5lb</td><td>1</td><td>$8.99</td></tr>"
            "<tr><td>Pork and Chive Dumplings, Frozen 1lb</td><td>2</td><td>$4.49</td></tr>"
            "<tr><td>Shipping</td><td>$0.00</td></tr><tr><td>Subtotal</td><td>$17.97</td></tr>"
            "<tr><td>Coupon</td><td>-$1.69</td></tr><tr><td>Tips</td><td>$3.00</td></tr>"
            "<tr><td>Amount paid</td><td>$19.28</td></tr></table></body></html>"
        ).encode("utf-8"),
        "receipt/weee-stacked-2026": (
            "<html><body><div>Get something for free?</div><div>30% off</div><div>$3.99</div>"
            "<div>Order number #123456789</div><div>Order date 2026-03-01</div>"
            "<div>Delivery date 2026-03-03</div>"
            "<div>Delivery window Tuesday 03:00 PM - 09:00 PM</div>"
            "<div>Items</div><div>Ordered items</div><div>Qty Price</div>"
            "<div>Jasmine Rice 5lb</div><div><span>1</span> <span>$8.99</span></div>"
            "<div>Shoyu Ramen 12.5oz</div><div><span>2</span> <span>$2.99</span></div>"
            "<div><span>Subtotal</span> <span>$14.97</span></div>"
            "<div><span>Service fee</span> <span>$1.00</span></div>"
            "<div><span>Tips</span> <span>$2.00</span></div>"
            "<div><span>Payment total</span> <span>$17.97</span></div></body></html>"
        ).encode("utf-8"),
        # The parser of a restaurant receipt reads the same page: a made-up Seamless receipt.
        "receipt/seamless-2026": (
            "<html><body><div>ASAP 6:15 PM - 6:45 PM to 12 Example St, Sampletown, NY</div>"
            "<div>Thai Example Kitchen</div><div>Total: $41.47</div>"
            "<div>Ordered: Mar 3, 2026 6:15:00pm</div>"
            "<div>Order number: #12345678-1234567</div>"
            "<table><tr><td>1</td><td>Pad Thai</td><td>$14.50</td></tr>"
            "<tr><td>2</td><td>Spring Rolls • Peanut sauce $1.00</td><td>$13.00 $1.00</td></tr>"
            "<tr><td>Items subtotal</td><td>$27.50</td></tr><tr><td>Tip</td><td>$7.54</td></tr>"
            "<tr><td>Total charged</td><td>$41.47</td></tr></table></body></html>"
        ).encode("utf-8"),
        # The mail that confirms an order names the restaurant in bold after "order from".
        "receipt/seamless-confirmation-2020": (
            "<html><body><table><tr><td><span><b>Hello Pat,</b></span>"
            "<span>Your delivery order from <b>Thai Example Kitchen</b> is being prepared.</span></td></tr></table>"
            "<div>Order placed Mar 3, 2020 6:15:00pm #12345678-1234567</div>"
            "<table><tr><td>1</td><td>Pad Thai</td><td>$14.50</td></tr>"
            "<tr><td>Items subtotal</td><td>$14.50</td></tr><tr><td>Tip</td><td>$3.00</td></tr></table></body></html>"
        ).encode("utf-8"),
        # A made-up receipt of a restaurant that uses Toast, for the parser of that form.
        "receipt/toast-2026": (
            "<html><body><div>Thank you for your order.</div>"
            "<div>Example Chicken Shack 12 Sample Ave Sampletown, NY 10001</div>"
            "<table><tr><td>Check #12</td><td>Table 4</td></tr>"
            "<tr><td>Ordered:</td><td>3/14/26 7:05 PM</td></tr></table>"
            "<table><tr><td>2 Chicken Sandwich</td><td>$28.00</td></tr>"
            "<tr><td>Extra cheese</td><td>$1.50</td></tr><tr><td>No onions</td></tr>"
            "<tr><td>Subtotal</td><td>$29.50</td></tr><tr><td>Tax</td><td>$2.62</td></tr>"
            "<tr><td>Total</td><td>$32.12</td></tr></table></body></html>"
        ).encode("utf-8"),
        # A made-up receipt of a shop that uses Square, for the parser of that form.
        "receipt/square-2026": (
            "<html><body><div>Receipt for $18.79 at Example Bakery on Mar 14 2026 at 9:05 AM.</div>"
            "<div>Example Bakery</div>"
            "<table><tr><td>Latte</td><td>$5.50</td></tr><tr><td colspan=2>Oat milk</td></tr>"
            "<tr><td>Croissant x 2</td><td>$9.00</td></tr>"
            "<tr><td>Purchase Subtotal</td><td>$14.50</td></tr>"
            "<tr><td>Sales Tax (8.875%)</td><td>$1.29</td></tr><tr><td>Tip</td><td>$3.00</td></tr>"
            "<tr><td>Total</td><td>$18.79</td></tr></table></body></html>"
        ).encode("utf-8"),
        # The JSON of the Gmail adapter: a page of the list, the last page, a message.
        "gmail_json/list-page": b'{"messages":[{"id":"18c2a9f0e1","threadId":"18c2a9f0e1"},{"id":"18c2a9f0e2","threadId":"t"}],"nextPageToken":"0123","resultSizeEstimate":2}',
        "gmail_json/list-last-page": b'{"resultSizeEstimate":0}',
        "gmail_json/message": ('{"id":"18c2a9f0e1","threadId":"18c2a9f0e1","raw":"' + raw + '"}').encode("ascii"),
        "gmail_json/message-with-padding": b'{"raw":"aGk=","sizeEstimate":2}',
        # The reader of recipe pages: a page with a recipe block, a block that is a list, an
        # address of a page, and an ingredient line.
        "recipe_page/page": (ROOT / "tests" / "fixtures" / "synthetic" / "pages" / "fried-rice.html").read_bytes(),
        "recipe_page/list": b'<script type="application/ld+json">[{"@type":"WebSite","name":"x"},{"@type":["Recipe"],"name":"Soup","recipeYield":4,"recipeIngredient":["1 onion, diced","2 cups stock (or water)"]}]</script>',
        "recipe_page/address": b"https://cooking.example.com/recipes/1-fried-rice?x=1",
        "recipe_page/line": "1 1/2 pounds boneless, skinless chicken thighs (about 4)".encode("utf-8"),
    }
    for number, size in enumerate(("36ct, 0.17oz ea", "1/2 gallon", "approx. 1.5lb", "10-12ct", "375ml", "1 dozen", "64\ufb02 oz", "0ct")):
        out[f"pack/size-{number}"] = size.encode("utf-8")
    return out


def main(argv: list[str]) -> int:
    wanted = seeds()
    missing_target = [target for target in TARGETS if not any(name.startswith(target + "/") for name in wanted)]
    if missing_target:
        print("FAIL: no seed for the target", ", ".join(missing_target))
        return 1
    if argv == ["--check"]:
        errors = []
        present = {path.relative_to(SEEDS).as_posix() for path in SEEDS.rglob("*") if path.is_file()} if SEEDS.is_dir() else set()
        for name in sorted(set(wanted) - present):
            errors.append(f"fuzz/seeds/{name}: the seed is missing")
        for name in sorted(present - set(wanted)):
            errors.append(f"fuzz/seeds/{name}: not a seed that the script writes")
        for name in sorted(set(wanted) & present):
            if (SEEDS / name).read_bytes() != wanted[name]:
                errors.append(f"fuzz/seeds/{name}: not the bytes that the script writes")
        for error in errors:
            print("ERROR:", error)
        if errors:
            print("FAIL: run python3 scripts/fuzz_seeds.py, and do not edit a seed by hand")
            return 1
        print(f"PASS: {len(wanted)} seeds for {len(TARGETS)} targets are what scripts/fuzz_seeds.py writes")
        return 0
    if argv:
        print("usage: scripts/fuzz_seeds.py [--check]")
        return 2
    for name, data in wanted.items():
        path = SEEDS / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    print(f"wrote {len(wanted)} seeds for {len(TARGETS)} targets below fuzz/seeds/")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
