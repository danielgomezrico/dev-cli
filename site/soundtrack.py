"""Workshop desk, morphable plasticine clay, stoneware keycaps, marimba and felt piano in D major."""

import sys
from concurrent.futures import ProcessPoolExecutor

import numpy as np
from mixer import Step, write_touch

MOTIF = [(0, "D4"), (1, "F#4"), (1.5, "A4"), (3, "B4"), (4, "A4"), (5.5, "F#4"), (6.5, "E4")]
SCALE = ["D4", "E4", "F#4", "A4", "B4", "D5", "E5"]
EVERY = lambda gap, since, until: list(np.arange(since, until, gap))


def clay_lump(s: Step, cue: str, db: float, i: int, pan: float = 0.0, echo: float | None = None) -> None:
    s.hit("land/soft" if i % 2 == 0 else "thump/soft", cue, db, pan, seed=i % 4, echo=echo)
    s.hit("step/mud", cue, db - 7 - (i % 3) * 0.5, pan, seed=i % 3, echo=echo)
    s.hit("pop/soft", cue, db - 11, pan, seed=(i + 1) % 3, echo=echo)


def keycap(s: Step, cue: str, db: float, pan: float = 0.0, seed: int = 0, echo: float | None = None) -> None:
    s.hit("tap/tone", cue, db, pan, seed=seed, echo=echo)
    s.hit("tap/table", cue, db - 3, pan, seed=seed, echo=echo)


def typed(s: Step, cue: str, db: float = -8, pan: float = 0.2, seed: int = 0) -> None:
    s.hit("tap/tone", cue, db + 1, pan, seed=seed)
    s.hit("uisfx:soft/typing", cue, db, pan, soft=True)


def printed(s: Step, cue: str, db: float = -8, pan: float = 0.2, seed: int = 0) -> None:
    s.hit("tap/table", cue, db, pan, seed=seed)
    s.hit("pop/soft", cue, db - 5, pan, seed=seed % 3)


def morning() -> Step:
    s = Step("morning", -23)
    s.bed("room_tone/quiet", -14, rise=0.6)
    s.bed("rain/window", -22, rise=0.9)
    s.hit("tap/tone", "boot", -6, -0.2, seed=3, echo=-6)
    s.hit("uisfx:soft/connect", "boot", -14, -0.2)
    s.hit("thump/soft", "wake", -9, 0.05, seed=1, echo=-6)
    s.hit("pop/soft", "wake", -11, 0.05, seed=2)
    s.play("felt_piano", "wake", "A4", -7, 0.08)
    typed(s, "pick", -6, 0.2, 1)
    s.play("marimba", "pick", "D4", -7, 0.2)
    typed(s, "auto", -6, 0.2, 2)
    s.play("marimba", "auto", "A4", -7, 0.2)
    s.hit("tap/tone", "hum", -11, -0.3, seed=2, echo=-6)
    s.play("marimba", "hum", "F#4", -8, -0.15)
    s.line("marimba", MOTIF, 0, -6)
    s.line("felt_piano", [(0, "D3"), (4, "G3"), (8, "B2"), (11, "A2")], 0, -8)
    return s


def spawn() -> Step:
    s = Step("spawn", -20)
    s.bed("room_tone/quiet", -16)
    s.bed("rain/window", -24)
    s.hit("whoosh/fast", 0, -10, peak=True)
    agents = [("ag1", "D4", -0.35), ("ag2", "F#4", -0.12), ("ag3", "A4", 0.16), ("ag4", "B4", 0.38)]
    for i, (cue, pitch, pan) in enumerate(agents):
        s.hit("thump/soft", cue, -4, pan, seed=i, echo=-7)
        s.hit("pop/soft", cue, -8, pan, seed=(i + 1) % 3, echo=-8)
        s.play("marimba", cue, pitch, -5, pan)
        s.hit("tap/tone", cue, -10, pan, seed=i)
    clay_lump(s, "mods", -2, 1, 0.32, echo=-7)
    s.hit("uisfx:soft/receive", "mods", -13, 0.32)
    s.play("felt_piano", "mods", "E3", -5, 0.25)
    s.line("marimba", [(0, "D4"), (1, "A4"), (2, "F#4"), (3, "A4")], s.loop_from, -7)
    s.line("nylon_guitar", [(0, "D3"), (2, "A3")], s.loop_from, -9)
    return s


def bloat() -> Step:
    s = Step("bloat", -18)
    s.bed("room_tone/quiet", -18)
    s.bed("rain/window", -24)
    s.hit("whoosh/deep", 0, -9, peak=True)
    lumps = [
        ("targ", "D3", -0.28, True),
        ("xcode", "D#3", 0.28, True),
        ("pods", "E3", -0.22, False),
        ("grad", "F3", 0.25, True),
        ("sim", "F#3", 0.0, False),
        ("dirty", "G3", 0.36, True),
    ]
    for i, (cue, pitch, pan, has_bubble) in enumerate(lumps):
        clay_lump(s, cue, -3 + i * 0.4, i, pan, echo=-8)
        s.play("marimba", cue, pitch, -5 + i * 0.4, pan)
        if has_bubble:
            s.hit("uisfx:soft/receive", cue, -14, pan)
    clay_lump(s, "squash", -1, 6, 0.0, echo=-7)
    s.play("pizzicato", "squash", "G#3", -3)
    s.hit("tom/floor", "groan", -2, echo=-7)
    s.hit("land/heavy", "groan", -4, echo=-8)
    s.line("pizzicato", [(b, "D3") for b in EVERY(1, 0, 4)] + [(b, "D3") for b in EVERY(0.5, 4, s.loop_from)], 0, -5, hold=0.45)
    s.line(
        "pizzicato",
        [(b, ["D3", "A#2", "G2", "A2"][int(b) % 4]) for b in EVERY(0.5, s.loop_from, s.beats)],
        0,
        -5,
        hold=0.4,
    )
    s.drum("tick/wood", EVERY(0.5, 2, s.beats), -14, 0.28)
    s.drum("shaker/tick", EVERY(0.5, s.loop_from + 0.25, s.beats), -16, -0.28)
    return s


def crash() -> Step:
    s = Step("crash", -27)
    s.silence("halt", s.beats)
    s.bed("room_tone/quiet", -12, rise=1.2)
    s.bed("rain/window", -18, rise=1.5)
    clay_lump(s, "err", 0, 2, 0.0, echo=-12)
    s.hit("uisfx:soft/warning", "err", -12, 0.0)
    s.hit("tap/tone", "ask", -10, 0.15, seed=1)
    s.hit("uisfx:soft/typing", "ask", -12, 0.15, soft=True)
    s.hit("drip/plink", "sweat", -7, -0.14, seed=1)
    return s


def scan() -> Step:
    s = Step("scan", -17)
    s.bed("room_tone/quiet", -18)
    s.bed("rain/window", -25)
    keycap(s, "cmd", -2, -0.34, seed=1)
    s.hit("uisfx:soft/typing", "cmd", -9, 0.2, soft=True)
    s.play("marimba", "cmd", "D4", -4, -0.3)

    s.hit("thump/soft", "lift", -3, 0.0, seed=2)
    s.hit("pop/soft", "lift", -6, 0.0, seed=0)
    s.play("felt_piano", "lift", "F#4", -4, -0.1)
    s.play("marimba", "lift", "A4", -5, 0.1)

    s.hit("tap/tone", "safe", -5, 0.05, seed=2)
    s.hit("uisfx:soft/check", "safe", -11, 0.05)
    s.play("marimba", "safe", "B4", -4, 0.05)

    keycap(s, "shield", -3, 0.34, seed=2)
    s.hit("uisfx:soft/lock", "shield", -11, 0.34)
    s.play("felt_piano", "shield", "D5", -3, 0.3)

    s.hit("rise/reverse", "stamp", -11, peak=True)
    s.silence("hold", "stamp")
    clay_lump(s, "stamp", -1, 0, 0.05)
    s.hit("tap/table", "stamp", -2, 0.05, seed=0)
    for i, pitch in enumerate(("D2", "A2", "D3", "F#3", "A3", "D4", "F#4", "A4", "D5")):
        inst = "upright_bass" if i == 0 else "nylon_guitar" if i < 5 else "felt_piano"
        s.play(inst, s.cues["stamp"] + i * 0.045, pitch, -2, -0.32 + i * 0.08)

    s.line("marimba", MOTIF, s.loop_from, -3)
    s.line("felt_piano", [(0, "G2"), (2, "D3"), (4, "A2"), (6, "D3")], s.loop_from, -5)
    s.drum("shaker/tick", EVERY(0.5, s.loop_from, s.beats), -18, 0.25)
    s.drum("kick/soft", EVERY(2, s.loop_from, s.beats), -10)
    return s


def clean() -> Step:
    s = Step("clean", -18)
    s.bed("room_tone/quiet", -17)
    s.bed("rain/window", -25)
    s.hit("whoosh/fast", 0, -9, peak=True)
    wipes = [("w1", "D4"), ("w2", "E4"), ("w3", "F#4"), ("w4", "A4"), ("w5", "B4")]
    for i, (cue, pitch) in enumerate(wipes):
        s.hit("pop/soft", cue, -2 - i * 0.3, 0.26, seed=i % 3, echo=-8)
        s.hit("thump/soft", cue, -5 - i * 0.3, 0.26, seed=(i + 1) % 3, echo=-8)
        s.play("marimba", cue, pitch, -2, 0.2)
        s.play("felt_piano", cue, pitch, -8, 0.1)

    s.hit("thump/soft", "kept", -4, 0.3, seed=2, echo=-8)
    s.hit("uisfx:soft/snap", "kept", -11, 0.3)
    s.play("felt_piano", "kept", "F#4", -4, 0.25)
    s.play("marimba", "kept", "A4", -4, 0.3)

    s.line("marimba", [(0, "D4"), (1, "F#4"), (2, "A4"), (3, "D5")], s.loop_from, -4)
    s.line("nylon_guitar", [(0, "D3"), (2, "A3")], s.loop_from, -6)
    s.drum("shaker/tick", EVERY(0.5, s.loop_from, s.beats), -18, 0.25)
    return s


def agent() -> Step:
    s = Step("agent", -18)
    s.bed("room_tone/quiet", -17)
    s.bed("rain/window", -25)
    s.hit("whoosh/deep", 0, -11, peak=True)
    typed(s, "run", -4, -0.2, 1)
    s.play("marimba", "run", "D4", -5, -0.2)
    clay_lump(s, "fail", -1, 2, 0.0, echo=-10)
    s.hit("uisfx:soft/warning", "fail", -12)
    s.play("pizzicato", "fail", "G#3", -3)
    s.hit("cork/pop", "hook", -4, -0.22, seed=0, echo=-8)
    s.hit("uisfx:soft/connect", "hook", -11, -0.22)
    s.play("marimba", "hook", "E4", -2, -0.15)
    typed(s, "fix", -4, 0.1, 2)
    s.play("marimba", "fix", "F#4", -3, 0.0)
    s.play("felt_piano", "fix", "D3", -6)
    s.hit("pop/soft", "free", -2, 0.2, seed=1, echo=-8)
    s.hit("thump/soft", "free", -5, 0.2, seed=2, echo=-8)
    s.play("marimba", "free", "A4", -2, 0.2)
    s.play("nylon_guitar", "free", "A3", -4)
    s.hit("thump/soft", "pass", -4, 0.1, seed=1, echo=-8)
    s.hit("uisfx:soft/success", "pass", -12, 0.1)
    for i, pitch in enumerate(("D2", "A2", "D3", "F#3", "A3", "D4", "F#4", "D5")):
        s.play("upright_bass" if i == 0 else "nylon_guitar" if i < 5 else "felt_piano", s.cues["pass"] + i * 0.045, pitch, -3, -0.28 + i * 0.08)
    s.line("pizzicato", [(b, "D3") for b in EVERY(0.5, 2.5, s.cues["hook"])], 0, -9, hold=0.4)
    s.line("nylon_guitar", [(b, ["D3", "A3", "G3", "A3"][int(b - s.cues["hook"]) % 4]) for b in EVERY(1, s.cues["hook"], s.cues["pass"])], 0, -9)
    s.line("marimba", MOTIF, s.loop_from, -4)
    s.line("felt_piano", [(0, "G2"), (2, "D3"), (4, "A2"), (6, "D3")], s.loop_from, -6)
    s.drum("shaker/tick", EVERY(0.5, s.loop_from, s.beats), -18, 0.25)
    return s


def when() -> Step:
    s = Step("when", -21)
    s.bed("room_tone/quiet", -15)
    s.bed("rain/window", -24)
    s.hit("whoosh/fast", 0, -12, peak=True)
    for i, (cue, pitch, pan) in enumerate((("you", "D4", -0.3), ("open", "F#4", -0.15), ("error", "A4", 0.3))):
        printed(s, cue, -4, pan, i)
        s.hit("thump/soft", cue, -5, pan, seed=i, echo=-8)
        s.play("marimba", cue, pitch, -3, pan)
        s.play("felt_piano", cue, pitch.replace("4", "3"), -7, pan)
    s.line("nylon_guitar", [(0, "D3"), (2, "A3"), (4, "G3"), (6, "A3")], 1, -10)
    s.line("marimba", [(0, "D4"), (1, "F#4"), (2, "A4"), (4, "B4"), (5, "A4"), (6.5, "E4")], s.loop_from, -6)
    s.line("felt_piano", [(0, "D3"), (4, "G2")], s.loop_from, -8)
    return s


def install() -> Step:
    s = Step("install", -23)
    s.bed("room_tone/quiet", -13, rise=1.0)
    s.bed("night/crickets", -20, rise=1.5)
    for start in (0, 8):
        s.line("felt_piano", [(0, "D4"), (1.5, "F#4"), (3, "A4"), (5, "F#4"), (6.5, "D4")], start, -6 - start / 8)
        s.line("nylon_guitar", [(0, "D3"), (0.5, "A3"), (4, "G2"), (4.5, "D3")], start, -8)
    s.hit("sigh/person", "sigh", -15, 0.12, soft=True)
    typed(s, "paste", -5, 0.2, 1)
    s.play("marimba", "paste", "D4", -6)
    typed(s, "hooks", -7, 0.2, 2)
    s.play("marimba", "hooks", "A4", -7)
    return s


STEPS = {
    "morning": morning,
    "spawn": spawn,
    "bloat": bloat,
    "crash": crash,
    "scan": scan,
    "clean": clean,
    "agent": agent,
    "when": when,
    "install": install,
}


def build(id: str) -> str:
    return write_touch("marimba", SCALE) if id == "touch" else STEPS[id]().write()


def render() -> None:
    with ProcessPoolExecutor(max_workers=6) as pool:
        for line in pool.map(build, sys.argv[1:] or [*STEPS, "touch"]):
            print(line, flush=True)


if __name__ == "__main__":
    render()
