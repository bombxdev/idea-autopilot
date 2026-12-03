# Idea Autopilot voice-over runner (ISSUE-222). The app writes this file next to a film and runs it with the owner's
# own Python and edge-tts package (installed by the owner: pip install edge-tts). It speaks every line with word
# timings and prints one JSON result. edge-tts is used as an outside tool; none of its code is copied here.
# Usage: python voice.py job.json   job = {"rate": "+8%", "items": [{"text": "...", "voices": ["th-TH-..."], "pitch": "+0Hz", "out": "x.mp3"}]}
# Each person keeps one voice (ISSUE-230): "voices" holds only theirs, tried a few times; when that voice will not say
# some of their lines, the whole person moves to "alt" (ISSUE-239), so no line is left silent.
import asyncio
import json
import os
import sys
import time

# Offices that inspect HTTPS have their own root certificate in the Windows store: trust the system store.
try:
    import truststore
except ImportError:
    try:
        from pip._vendor import truststore
    except Exception:
        truststore = None
if truststore is not None:
    try:
        truststore.inject_into_ssl()
    except Exception:
        pass

import edge_tts


async def speak(text, voice, rate, pitch, out, volume="+0%"):
    # short waits: a voice that does not answer is tried again or swapped instead of hanging a minute
    c = edge_tts.Communicate(text, voice, rate=rate, pitch=pitch, volume=volume, boundary="WordBoundary", connect_timeout=10, receive_timeout=15)
    words, got = [], 0
    with open(out, "wb") as f:
        async for ch in c.stream():
            if ch["type"] == "audio":
                f.write(ch["data"])
                got += len(ch["data"])
            elif ch["type"] == "WordBoundary":
                words.append([ch["offset"] / 1e7, ch["duration"] / 1e7, ch["text"]])
    if not got:
        raise RuntimeError("no audio")
    return words


def say(it, voice, rate, tries, out=None):
    err = ""
    for n in range(tries):
        if n:
            time.sleep(min(1.5 * n, 4))  # a pause before trying again, not three tries in the same second
        try:
            return asyncio.run(speak(it["text"], voice, it.get("rate", rate), it.get("pitch", "+0Hz"), out or it["out"], it.get("volume", "+0%"))), voice, ""
        except Exception as e:  # a voice that does not answer: try again
            err = str(e) or type(e).__name__
    return None, "", err


# ISSUE-271: edge-tts mp3 is 48 kbit/s mono, 6000 bytes a second
MP3_BYTES_PER_S = 6000


def pieces(text):
    """The same line said in smaller parts: Premwadee drops whole sentences, but its parts go through."""
    plain = text.replace("…", " ").replace("...", " ").replace("!", " ").replace("?", " ").replace('"', " ")
    parts = [p for p in plain.split() if p.strip()]
    return parts if len(parts) > 1 else []


def say_split(it, voice, rate, out):
    """Say the line part by part in the SAME voice, then join the sound and shift the word times."""
    small = pieces(it["text"])
    if not small:
        return None, "", "one piece"
    # two halves first (one short pause), every phrase alone only if a half is still dropped
    h = (len(small) + 1) // 2
    for parts in ([" ".join(small[:h]), " ".join(small[h:])], small):
        r = join_parts(it, voice, rate, out, parts)
        if r[0] is not None:
            return r
    return r


def join_parts(it, voice, rate, out, parts):
    words, data, t = [], b"", 0.0
    for n, p in enumerate(parts):
        tmp = out + f".part{n}.mp3"
        w, used, err = say(dict(it, text=p), voice, rate, 2, tmp)
        if w is None:
            return None, "", err
        with open(tmp, "rb") as f:
            b = f.read()
        os.remove(tmp)
        words += [[a + t, d, x] for a, d, x in w]
        data += b
        t += len(b) / MP3_BYTES_PER_S
    with open(out, "wb") as f:
        f.write(data)
    return words, voice, ""


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        job = json.load(f)
    rate = job.get("rate", "+0%")
    items = job.get("items", [])
    out = []
    for it in items:
        words, used, err = say(it, it["voices"][0], rate, 3)
        out.append({"out": it["out"], "voice": used, "words": words, "error": None if words is not None else err})
    failed = [k for k, r in enumerate(out) if r["words"] is None]
    if failed:
        # the service drops a voice now and then: a pause, then once more
        time.sleep(3)
        for k in failed:
            words, used, err = say(items[k], items[k]["voices"][0], rate, 2)
            if words is not None:
                out[k].update(voice=used, words=words, error=None)
    # ISSUE-271: still unsaid → the same voice in parts, so nobody has to change voice
    for k in [k for k, r in enumerate(out) if r["words"] is None]:
        words, used, err = say_split(items[k], items[k]["voices"][0], rate, items[k]["out"])
        if words is not None:
            out[k].update(voice=used, words=words, error=None)
    narrator_voice = job.get("narrator_voice", "")
    # ISSUE-239: some lines the service will never say in one voice (th-TH-Premwadee closes the connection on certain
    # sentences, every time), while the other voice says them. Words on screen with no voice sound broken, so:
    # a person with ANY line left unsaid moves to the other voice as a whole when that voice says all of their lines
    # (they still sound like one person, ISSUE-234); else they keep theirs and only the missing lines use the other one.
    people = {}
    for k, it in enumerate(items):
        people.setdefault(it.get("who", str(k)), []).append(k)
    for who, ks in people.items():
        missing = [k for k in ks if out[k]["words"] is None]
        alt = items[ks[0]].get("alt")
        if not missing or not alt:
            continue
        trial = {}
        for k in ks:
            tmp = items[k]["out"] + ".alt.mp3"
            words, used, err = say(items[k], alt, rate, 2, tmp)
            trial[k] = (words, used, err, tmp)
        # ISSUE-271 (owner's rule): the storyteller never moves as a whole, and nobody moves as a whole onto the
        # storyteller's voice: the narrator moved onto the turtle's voice and the two sounded the same
        whole = who != "narrator" and alt != narrator_voice
        if whole and all(trial[k][0] is not None for k in ks):
            for k in ks:
                words, used, _, tmp = trial[k]
                os.replace(tmp, items[k]["out"])
                out[k].update(voice=used, words=words, error=None)
        else:
            for k in missing:
                words, used, err, tmp = trial[k]
                if words is not None:
                    os.replace(tmp, items[k]["out"])
                    out[k].update(voice=used, words=words, error=None)
        for k in ks:
            try:
                os.remove(trial[k][3])
            except OSError:
                pass
    sys.stdout.write(json.dumps(out, ensure_ascii=False))


main()
