#!/usr/bin/env python3
"""Today's tasks and events for a desktop bar (issue #93). Guide: docs/guides/WIDGET.md.

Prints JSON for Waybar, or SwiftBar lines when SwiftBar runs it (SWIFTBAR=1). Read-only.
Python standard library only. `--self-check` tests the formatting without a server.
The address and the token are never printed, so no error text from the network is shown.
"""

import html
import json
import os
import re
import stat
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path

TIMEOUT = 8  # seconds
MAX_BYTES = 8_000_000
MAX_ROWS = 10
MAX_TITLE = 60


class Problem(Exception):
    """A state to show: CSS class, short text, one sentence of help."""


def load_config():
    url, token = os.environ.get("HELVYX_WIDGET_URL"), os.environ.get("HELVYX_WIDGET_TOKEN")
    if not (url and token):
        base = os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config"
        path = Path(os.environ.get("HELVYX_WIDGET_CONFIG") or Path(base) / "helvyx" / "widget.conf")
        try:
            with open(path, encoding="utf-8") as file:
                info = os.fstat(file.fileno())
                if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) & 0o077:
                    raise Problem("config", "Helvyx : réglage", "widget.conf doit être lisible par toi seul : chmod 600.")
                pairs = dict(line.split("=", 1) for line in file if "=" in line and not line.lstrip().startswith("#"))
        except (OSError, UnicodeError):
            raise Problem("config", "Helvyx : réglage", "Fichier widget.conf introuvable ou illisible.") from None
        values = {key.strip(): value.strip() for key, value in pairs.items()}
        url, token = url or values.get("url"), token or values.get("token")
    if not token or not re.match(r"https?://[^/\s]", url or ""):
        raise Problem("config", "Helvyx : réglage", "Il faut une adresse (http ou https) et un jeton.")
    return url.rstrip("/"), token


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """urllib would send the token on to the new address."""

    def redirect_request(self, *args):
        return None


def fetch(url, token, path):
    try:
        request = urllib.request.Request(url + path, headers={"Authorization": f"Bearer {token}", "User-Agent": "Helvyx widget"})
        with urllib.request.build_opener(NoRedirect).open(request, timeout=TIMEOUT) as response:
            body = response.read(MAX_BYTES + 1)
        if len(body) > MAX_BYTES:
            raise ValueError
        return json.loads(body)
    except urllib.error.HTTPError as error:
        if error.code in (401, 403):
            raise Problem("auth", "Helvyx : jeton refusé", "Crée un nouveau jeton sur le serveur : helvyx agent token.") from None
        raise Problem("offline", "Helvyx : erreur", f"Le serveur a répondu {error.code}.") from None
    except Exception:  # network, TLS, bad address or token characters, not JSON
        raise Problem("offline", "Helvyx inaccessible", "Le serveur ne répond pas. Vérifie le réseau et l’adresse.") from None


def local(value):
    """API date to local time. Python before 3.11 reads neither "Z" nor every length of fraction."""
    return datetime.fromisoformat(re.sub(r"\.\d+", "", value).replace("Z", "+00:00")).astimezone()


def midnight(day):
    return datetime(day.year, day.month, day.day).astimezone()


def clean(text):
    """One printable line, cut when long. Titles come from outside."""
    text = " ".join("".join(c if c.isprintable() else " " for c in str(text or "")).split())
    return text if len(text) <= MAX_TITLE else text[: MAX_TITLE - 1].rstrip() + "…"


def plural(count, word):
    return f"{count} {word}{'s' if count > 1 else ''}"


def capped(title, rows):
    more = len(rows) - MAX_ROWS
    return (title, rows[:MAX_ROWS] + ([f"et {plural(more, 'autre')}"] if more > 0 else [])) if rows else None


def summary(tasks, events, now):
    """Same day rules as the page Aujourd'hui. Returns class, bar text, [(title, rows)]; plain text, not escaped."""
    now = now.astimezone()
    start, end = midnight(now), midnight(now + timedelta(days=1))
    late, today = [], []
    for task in tasks:
        if not task.get("due_at") or task["status"] not in ("open", "late"):
            continue
        due = local(task["due_at"])
        if due < now:
            late.append((due, f"{due:%d.%m} {clean(task['title'])}"))
        elif due < end:
            today.append((due, f"{'journée' if task.get('due_all_day') else f'{due:%H:%M}'} {clean(task['title'])}"))
    agenda, following = [], None
    for event in events:
        begin = local(event["occurrence_start"])
        finish = local(event["occurrence_end"]) if event.get("occurrence_end") else None
        if event["all_day"]:
            if begin < end and (finish or begin + timedelta(days=1)) > start:
                agenda.append((start, f"journée {clean(event['title'])}"))
        elif start <= begin < end:
            agenda.append((begin, f"{begin:%H:%M} {clean(event['title'])}"))
            if (finish or begin) >= now and (following is None or begin < following):
                following = begin
    rows = lambda pairs: [row for _, row in sorted(pairs, key=lambda pair: pair[0])]
    text = [f"{len(late)} en retard"] if late else []
    text += [plural(len(today), "tâche")] if today else []
    text += [f"{following:%H:%M}"] if following else []
    sections = [capped("En retard", rows(late)), capped("À faire", rows(today)), capped("Agenda", rows(agenda))]
    sections = [section for section in sections if section]
    state = "late" if late else "normal" if sections else "empty"
    return state, " · ".join(text) or ("Agenda" if agenda else "Rien de prévu"), sections or [("Aujourd’hui", ["Rien de prévu"])]


def waybar(state, text, sections):
    escape = lambda value: html.escape(value, quote=False)  # Pango markup
    tooltip = "\n\n".join("\n".join([f"<b>{escape(title)}</b>", *map(escape, rows)]) for title, rows in sections)
    return json.dumps({"text": escape(text), "tooltip": tooltip, "class": state}, ensure_ascii=False)


def swiftbar(state, text, sections):
    # After "|" SwiftBar reads options, and one of them runs a command: a title must never bring its own.
    line = lambda value: value.replace("|", "¦") + " | emojize=false symbolize=false"
    out = [line(text)]
    for title, rows in sections:
        out += ["---", line(title), *map(line, rows)]
    return "\n".join(out)


def main():
    show = swiftbar if os.environ.get("SWIFTBAR") else waybar
    try:
        url, token = load_config()
        now = datetime.now(timezone.utc)
        bounds = urllib.parse.urlencode({"from": midnight(now.astimezone()).isoformat(), "to": midnight(now.astimezone() + timedelta(days=1)).isoformat()})
        tasks, events = fetch(url, token, "/api/tasks?view=active"), fetch(url, token, f"/api/events?{bounds}")
        try:
            result = summary(tasks, events, now)
        except (KeyError, TypeError, ValueError, AttributeError):
            raise Problem("offline", "Helvyx : erreur", "Réponse illisible : le serveur et le widget n’ont pas la même version.") from None
    except Problem as problem:
        state, text, hint = problem.args
        result = state, text, [("Helvyx", [hint])]
    print(show(*result))


def self_check():
    os.environ["TZ"] = "Europe/Zurich"
    time.tzset()
    now = datetime(2026, 12, 22, 14, 0).astimezone()
    task = lambda title, due, **more: {"title": title, "due_at": due, "status": "open", "due_all_day": False, **more}
    event = lambda title, begin, finish=None, all_day=False: {"title": title, "occurrence_start": begin, "occurrence_end": finish, "all_day": all_day}

    assert summary([], [], now) == ("empty", "Rien de prévu", [("Aujourd’hui", ["Rien de prévu"])])
    assert summary([task("x", None)], [], now)[0] == "empty"
    # Time zone: 22:59Z is 23:59 here, 23:00Z is tomorrow. Fractions and "Z" are read.
    state, text, sections = summary([task("a", "2026-12-22T22:59:00.123456789Z"), task("b", "2026-12-22T23:00:00Z")], [], now)
    assert (state, text, sections) == ("normal", "1 tâche", [("À faire", ["23:59 a"])])
    # Late: open or kept late; done never counts.
    state, text, sections = summary([task("a", "2026-12-21T09:00:00Z"), task("b", "2026-12-20T09:00:00+01:00", status="late"), task("c", "2026-12-20T09:00:00Z", status="done")], [], now)
    assert (state, text, sections) == ("late", "2 en retard", [("En retard", ["20.12 b", "21.12 a"])])
    # All-day: the end is exclusive, and the last day of a long event still shows.
    assert summary([task("a", "2026-12-22T22:59:00Z", due_all_day=True)], [], now)[2] == [("À faire", ["journée a"])]
    assert summary([], [event("hier", "2026-12-20T23:00:00Z", "2026-12-21T23:00:00Z", True)], now)[0] == "empty"
    assert summary([], [event("long", "2026-12-20T23:00:00Z", "2026-12-22T23:00:00Z", True)], now)[1:] == ("Agenda", [("Agenda", ["journée long"])])
    # Midnight: 00:00 belongs to the day that starts. The bar shows the next event that is not over.
    events = [event("nuit", "2026-12-21T23:00:00Z", "2026-12-22T00:00:00Z"), event("cours", "2026-12-22T12:30:00Z", "2026-12-22T14:00:00Z"), event("demain", "2026-12-22T23:00:00Z")]
    assert summary([], events, now)[1:] == ("13:30", [("Agenda", ["00:00 nuit", "13:30 cours"])])
    # The day the clocks change has 25 hours.
    change = datetime(2026, 10, 25, 12, 0).astimezone()
    assert summary([task("a", "2026-10-25T22:30:00Z")], [], change)[1] == "1 tâche"
    # Titles from outside: markup, new lines, direction marks, length, SwiftBar options.
    nasty = "<b>R&D</b>\n\u202e| bash=/bin/true"
    result = summary([task(nasty, "2026-12-22T15:00:00Z")], [], now)
    assert json.loads(waybar(*result))["tooltip"] == "<b>À faire</b>\n16:00 &lt;b&gt;R&amp;D&lt;/b&gt; | bash=/bin/true"
    lines = swiftbar(*result).split("\n")
    assert len(lines) == 4 and all(line == "---" or line.count("|") == 1 for line in lines), lines
    assert len(clean("é" * 200)) == MAX_TITLE
    assert summary([task(str(n), "2026-12-22T15:00:00Z") for n in range(12)], [], now)[2][0][1][-1] == "et 2 autres"
    print("self-check: ok")


if __name__ == "__main__":
    self_check() if "--self-check" in sys.argv[1:] else main()
