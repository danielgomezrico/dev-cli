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


def leaps(s: Step, cue: str, db: float = -3, pan: float = 0.35) -> None:
    """dev lands out of the screen: fat, and still wobbling."""
    s.hit("thump/soft", cue, db, pan, seed=1)
    s.hit("step/mud", cue, db - 6, pan, seed=1)
    s.hit("jump/spring", cue, db - 9, pan, soft=True)


def dives(s: Step, cue: str, db: float = -4, pan: float = 0.2) -> None:
    s.hit("water/plop", cue, db, pan, soft=True)
    s.hit("pop/soft", cue, db - 2, pan, seed=2)
    s.play("marimba", cue, "D5", db - 2, pan)


def bitten(s: Step, cue: str, pitch: str, i: int, db: float = -3, pan: float = 0.34) -> None:
    s.hit("apple/bite", cue, db - 3, pan, seed=i, soft=True)
    s.hit("pop/soft", cue, db, pan, seed=i % 3)
    s.hit("thump/soft", cue, db - 5, pan, seed=(i + 1) % 3)
    s.play("marimba", cue, pitch, db, pan * 0.6)


def morning() -> Step:
    s = Step("morning", -22)
    s.bed("room_tone/quiet", -14, rise=0.6)
    s.bed("rain/window", -23, rise=0.9)
    s.hit("tap/tone", "boot", -6, -0.2, seed=3)
    s.hit("uisfx:soft/connect", "boot", -14, -0.2)
    typed(s, "type", -5, 0.0, 1)
    s.play("marimba", "type", "D4", -6, 0.0)
    leaps(s, "out")
    s.play("marimba", "out", "A4", -4, 0.2)
    s.play("felt_piano", "out", "D3", -6)
    bitten(s, "bite", "B4", 1)
    dives(s, "back")
    s.line("marimba", MOTIF[:5], s.loop_from, -7, stretch=0.75)
    s.line("felt_piano", [(0, "D3"), (4, "G3"), (8, "B2"), (11, "A2")], 0, -9)
    return s


def spawn() -> Step:
    s = Step("spawn", -19)
    s.bed("room_tone/quiet", -16)
    s.bed("rain/window", -25)
    s.hit("whoosh/fast", 0, -10, peak=True)
    agents = [("ag1", "D4", -0.4), ("ag2", "F#4", -0.2), ("ag3", "A4", 0.2), ("ag4", "B4", 0.4)]
    for i, (cue, pitch, pan) in enumerate(agents):
        s.hit("thump/soft", cue, -3, pan, seed=i)
        s.hit("pop/pluck", cue, -8, pan, seed=i % 3)
        s.hit("tap/tone", cue, -11, pan, seed=i)
        s.play("marimba", cue, pitch, -4, pan)
    clay_lump(s, "mods", -1, 1, 0.1)
    s.hit("jump/spring", "mods", -13, 0.1, soft=True)
    s.play("felt_piano", "mods", "E3", -5, 0.1)
    s.line("nylon_guitar", [(0, "D3"), (1, "A3"), (2, "F#3"), (3, "A3")], s.loop_from, -9)
    s.drum("tick/wood", EVERY(0.5, 4, s.beats), -15, 0.25)
    return s


def bloat() -> Step:
    s = Step("bloat", -17)
    s.bed("room_tone/quiet", -18)
    s.bed("rain/window", -25)
    s.hit("whoosh/deep", 0, -9, peak=True)
    lumps = [("targ", "D3", -0.1), ("xcode", "D#3", 0.25), ("pods", "E3", 0.0), ("grad", "F3", 0.25), ("sim", "F#3", 0.1)]
    for i, (cue, pitch, pan) in enumerate(lumps):
        clay_lump(s, cue, -3 + i * 0.4, i, pan)
        s.hit("drip/bloop", cue, -11 + i * 0.5, pan, seed=i % 3)
        s.play("marimba", cue, pitch, -5 + i * 0.4, pan)
    clay_lump(s, "squash", -1, 6, 0.0)
    s.hit("hiccup/person", "squash", -9, 0.0, soft=True)
    s.play("pizzicato", "squash", "G#3", -3)
    s.hit("tom/floor", "groan", -2)
    s.hit("land/heavy", "groan", -4)
    s.hit("jump/spring", "groan", -8, 0.0, soft=True)
    s.line("pizzicato", [(b, "D3") for b in EVERY(1, 0, 3)] + [(b, "D3") for b in EVERY(0.5, 3, s.loop_from)], 0, -5, hold=0.45)
    s.line("pizzicato", [(b, ["D3", "A#2", "G2", "A2"][int(b) % 4]) for b in EVERY(0.5, s.loop_from, s.beats)], 0, -5, hold=0.4)
    s.drum("tick/wood", EVERY(0.5, 2, s.beats), -14, 0.28)
    s.drum("shaker/tick", EVERY(0.5, s.loop_from + 0.25, s.beats), -16, -0.28)
    return s


def crash() -> Step:
    s = Step("crash", -25)
    s.silence("halt", s.beats)
    s.bed("room_tone/quiet", -12, rise=1.2)
    s.bed("rain/window", -18, rise=1.5)
    clay_lump(s, "err", -1, 2, 0.0)
    s.hit("uisfx:soft/warning", "err", -12, 0.0)
    clay_lump(s, "retry", 0, 0, 0.05)
    s.hit("jump/spring", "retry", -9, 0.05, soft=True)
    s.hit("toy/squeak", "retry", -14, 0.05, soft=True)
    s.hit("step/mud", "melt", -4, -0.2, seed=1)
    s.hit("drip/bloop", "melt", -7, -0.3, seed=1)
    s.hit("sigh/person", "melt", -14, 0.0, soft=True)
    s.hit("drip/plink", "sweat", -6, -0.14, seed=1)
    return s


def scan() -> Step:
    s = Step("scan", -17)
    s.bed("room_tone/quiet", -18)
    s.bed("rain/window", -25)
    keycap(s, "cmd", -2, -0.1, seed=1)
    s.hit("uisfx:soft/typing", "cmd", -9, 0.0, soft=True)
    s.play("marimba", "cmd", "D4", -4, -0.1)
    leaps(s, "out", -1)
    s.play("marimba", "out", "F#4", -3, 0.2)
    s.play("felt_piano", "out", "D3", -4)
    s.hit("step/mud", "lift", -6, 0.1, seed=1)
    s.hit("pop/soft", "lift", -5, 0.1, seed=1)
    s.line("marimba", [(i * 0.25, pitch) for i, pitch in enumerate(("D4", "E4", "F#4", "A4", "B4", "D5"))], s.cues["lift"], -4, 0.1)
    s.hit("uisfx:soft/lock", "safe", -6, -0.1)
    s.hit("tap/table", "safe", -7, -0.1, seed=1)
    s.play("felt_piano", "safe", "A4", -4, -0.1)
    s.hit("tap/tone", "hold", -9, 0.0, seed=1)
    s.hit("suck/in", "stamp", -9, 0.3, peak=True)
    s.silence(s.cues["hold"] + 0.5, "stamp")
    clay_lump(s, "stamp", -1, 0, 0.05)
    s.hit("tap/table", "stamp", -2, 0.0, seed=0)
    for i, pitch in enumerate(("D2", "A2", "D3", "F#3", "A3", "D4", "F#4", "A4", "D5")):
        inst = "upright_bass" if i == 0 else "nylon_guitar" if i < 5 else "felt_piano"
        s.play(inst, s.cues["stamp"] + i * 0.045, pitch, -2, -0.32 + i * 0.08)
    s.line("marimba", [(0, "D4"), (1, "F#4"), (1.5, "A4"), (3, "B4")], s.loop_from, -3)
    s.line("felt_piano", [(0, "G2"), (2, "D3")], s.loop_from, -5)
    s.drum("shaker/tick", EVERY(0.5, s.cues["stamp"] + 1, s.beats), -18, 0.25)
    s.drum("kick/soft", EVERY(1, s.loop_from, s.beats), -10)
    return s


def clean() -> Step:
    s = Step("clean", -17)
    s.bed("room_tone/quiet", -17)
    s.bed("rain/window", -25)
    s.hit("whoosh/fast", 0, -9, peak=True)
    for i, (cue, pitch) in enumerate((("w1", "D4"), ("w2", "E4"), ("w3", "F#4"), ("w4", "A4"), ("w5", "B4"), ("w6", "D5"))):
        bitten(s, cue, pitch, i)
    s.hit("burp/person", "burp", -5, 0.34, soft=True)
    s.hit("thump/soft", "burp", -6, 0.3, seed=1)
    s.hit("tom/floor", "burp", -9, 0.2)
    s.hit("pop/bubble", "kept", -4, -0.05, seed=0)
    s.hit("uisfx:soft/reward", "kept", -12, -0.05, soft=True)
    for i, pitch in enumerate(("D3", "A3", "D4", "F#4", "A4")):
        s.play("nylon_guitar" if i < 2 else "felt_piano", s.cues["kept"] + i * 0.06, pitch, -4, -0.2 + i * 0.1)
    s.play("marimba", "kept", "D5", -4, 0.0)
    dives(s, "back")
    s.drum("shaker/tick", EVERY(0.5, s.cues["kept"], s.beats), -17, 0.25)
    s.line("nylon_guitar", [(b, ["D3", "A3", "G3", "A3"][int(b) % 4]) for b in EVERY(1, s.cues["kept"] + 1, s.beats)], 0, -7)
    s.line("marimba", [(0, "D4"), (1, "F#4"), (2, "A4"), (3, "D5")], s.loop_from, -4)
    return s


def agent() -> Step:
    s = Step("agent", -17)
    s.bed("room_tone/quiet", -17)
    s.bed("rain/window", -25)
    s.hit("whoosh/deep", 0, -11, peak=True)
    typed(s, "run", -4, -0.2, 1)
    s.play("marimba", "run", "D4", -5, -0.2)
    clay_lump(s, "fail", -1, 2, 0.0)
    s.hit("uisfx:soft/warning", "fail", -12)
    s.play("pizzicato", "fail", "G#3", -3)
    leaps(s, "hook", -2)
    s.hit("uisfx:soft/connect", "hook", -11, 0.2)
    s.play("marimba", "hook", "E4", -2, 0.1)
    typed(s, "fix", -4, 0.0, 2)
    s.play("marimba", "fix", "F#4", -3, 0.0)
    s.hit("suck/in", "free", -6, 0.3, peak=True)
    bitten(s, "free", "A4", 2, -1)
    s.play("nylon_guitar", "free", "A3", -4)
    s.line("marimba", [(i * 0.125, pitch) for i, pitch in enumerate(("A4", "B4", "D5", "E5", "F#5", "A5"))], s.cues["free"], -8, 0.3)
    s.hit("thump/soft", "pass", -3, 0.1, seed=1)
    s.hit("uisfx:soft/success", "pass", -12, 0.1)
    for i, pitch in enumerate(("D2", "A2", "D3", "F#3", "A3", "D4", "F#4", "D5")):
        s.play("upright_bass" if i == 0 else "nylon_guitar" if i < 5 else "felt_piano", s.cues["pass"] + i * 0.045, pitch, -3, -0.28 + i * 0.08)
    dives(s, "back")
    s.line("pizzicato", [(b, "D3") for b in EVERY(0.5, 2.5, s.cues["hook"])], 0, -9, hold=0.4)
    s.line("nylon_guitar", [(b, ["D3", "A3", "G3", "A3"][int(b) % 4]) for b in EVERY(1, s.cues["hook"], s.beats)], 0, -8)
    s.line("marimba", [(0, "D4"), (1, "F#4"), (1.5, "A4"), (3, "B4")], s.loop_from, -4)
    s.drum("shaker/tick", EVERY(0.5, s.cues["pass"], s.beats), -18, 0.25)
    return s


def when() -> Step:
    s = Step("when", -21)
    s.bed("room_tone/quiet", -15)
    s.bed("rain/window", -24)
    s.hit("whoosh/fast", 0, -12, peak=True)
    for i, (cue, pitch) in enumerate((("you", "D4"), ("open", "F#4"), ("error", "A4"))):
        printed(s, cue, -5, 0.0, i)
        s.hit("toy/squeak", cue, -13 + i, 0.25, soft=True)
        s.hit("pop/pluck", cue, -7, 0.25, seed=i)
        s.play("marimba", cue, pitch, -3, 0.2)
    s.hit("thump/soft", "open", -5, 0.4, seed=1)
    bitten(s, "eat", "B4", 2, -3, 0.25)
    s.line("marimba", [(i * 0.125, pitch) for i, pitch in enumerate(("B4", "D5", "E5", "F#5", "A5"))], s.cues["eat"], -9, 0.25)
    s.line("nylon_guitar", [(0, "D3"), (2, "A3"), (4, "G3"), (6, "A3")], 1, -10)
    s.line("felt_piano", [(0, "D3"), (2, "G2")], s.loop_from, -8)
    return s


def install() -> Step:
    s = Step("install", -22)
    s.bed("room_tone/quiet", -13, rise=1.0)
    s.bed("night/crickets", -20, rise=1.5)
    for start in (0, 8):
        s.line("felt_piano", [(0, "D4"), (1.5, "F#4"), (3, "A4"), (5, "F#4"), (6.5, "D4")], start, -6 - start / 8)
        s.line("nylon_guitar", [(0, "D3"), (0.5, "A3"), (4, "G2"), (4.5, "D3")], start, -8)
    typed(s, "paste", -5, 0.0, 1)
    s.play("marimba", "paste", "D4", -6)
    leaps(s, "out", -5)
    s.play("marimba", "out", "A4", -6, 0.2)
    s.hit("yawn/person", "sigh", -19, -0.1, soft=True)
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
