# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "scipy", "soundfile>=0.13"]
# ///
"""Original Voxorb score and Foley. Regenerate with uv run compose.py, outside Cargo."""
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy.signal import butter, fftconvolve, sosfilt

RATE = 32000
TAU = 2 * np.pi
rng = np.random.default_rng(12345)


def clock(seconds):
    return np.arange(round(RATE * seconds)) / RATE


def noise(t, low, high):
    filt = butter(2, (low, high), btype="bandpass", fs=RATE, output="sos")
    x = sosfilt(filt, rng.standard_normal(t.size))
    return x / np.std(x)


def envelope(t, attack, decay):
    return (1 - np.exp(-t / attack)) * np.exp(-t / decay)


def tone(t, hz, bend=0):
    return np.sin(TAU * (t * hz + t * t * bend / 2))


def mix(track, sound, when, pan=0):
    start = round(when * RATE)
    segment = track[start:start + len(sound)]
    wave = sound[:len(segment)]
    if track.ndim == 2:
        wave = wave[:, None] * np.sqrt([1 - pan, 1 + pan])
    segment += wave


def write(name, x, rms, fade=0.012):
    n = round(fade * RATE)
    if n:
        ramp = np.sin(np.linspace(0, np.pi / 2, n)) ** 2
        x[:n].T[:] *= ramp
        x[-n:].T[:] *= ramp[::-1]
    x *= min(rms / np.sqrt(np.mean(x ** 2)), 0.69 / np.max(abs(x)))
    with sf.SoundFile(Path(__file__).with_name(name + ".ogg"), "w", RATE,
                      channels=1 if x.ndim == 1 else 2, subtype="VORBIS") as out:
        for i in range(0, len(x), 4096):
            out.write(x[i:i + 4096])
    print(f"{name:14} {len(x)/RATE:6.2f}s  rms {np.std(x):.3f}  peak {np.max(abs(x)):.3f}")


# The top voices share a five-note motif. Roots and inversions move independently.
CHORDS = {
    "D":  (38, 50, 57, 61, 66, 76),
    "G":  (31, 50, 55, 59, 66, 69),
    "Bm": (35, 47, 54, 57, 62, 73),
    "A":  (33, 45, 52, 59, 62, 69),
    "Em": (40, 52, 55, 59, 62, 66),
    "F#": (30, 49, 54, 57, 64, 69),
    "D6": (42, 50, 57, 59, 64, 69),
}
THEMES = {
    "day": (68, "D G Bm A D6 G Em A Bm F# G D Em G D6 A G D6 Em Bm G A D D",
            ["76 . 78 81 . . 78 .", "74 . . 71 . . . .", ". . 73 74 . 78 . .", "76 . . . . . . .",
             "69 . 74 . 76 . 78 .", "83 . . 81 78 . . .", "76 . . 74 . 71 69 .", ". . . . . . . ."]),
    "night": (54, "Bm Em G D F# Bm G A Em G D6 F# Bm A G Em Bm F# G D6 Em A Bm Bm",
              ["78 . . . 73 . 74 .", ". . 71 . . . . .", "69 . . 71 . . 78 .", "76 . . . . . . .",
               ". . . 69 73 . . .", "74 . . 76 78 . . .", "81 . 78 . . . 74 .", ". . 76 . . . . ."]),
    "orbit": (61, "D A Bm G D6 Em G A Bm A G D F# Em G A Em G Bm D6 G A D D",
              ["81 . . . . . 76 .", "83 . . . . . . .", ". . 78 . 81 . 85 .", "83 . . . . . . .",
               "81 . . . 76 . . .", "79 . 78 . . . 74 .", "71 . . . . . 69 .", ". . . . . . . ."]),
}


def score(name):
    bpm, progression, melody = THEMES[name]
    beat = 60 / bpm
    track = np.zeros((round((96 * beat + 9) * RATE), 2))

    def key(pos, midi, level, pan, bell=False):
        f = 440 * 2 ** ((midi - 69) / 12)
        t = clock(6)
        # Hammer attack, stretched partials and the beating of two strings.
        life = 1.3 * (330 / f) ** 0.36
        y = tone(t, f) + 0.51 * tone(t, f * 1.0018)
        y += 0.43 * tone(t, f * 2.002) * np.exp(-t * 2)
        y += 0.24 * tone(t, f * (4.012 if bell else 3.006)) * np.exp(-t * 3)
        y += 0.12 * tone(t, f * (6.78 if bell else 5.023)) * np.exp(-t * 9)
        y *= envelope(t, 0.006, life)
        y += 0.045 * noise(t, 300, 3900) * envelope(t, 0.001, 0.014)
        y *= np.minimum(1, (6 - t) * 5)
        start = pos * beat + rng.uniform(0, 0.026)
        mix(track, y * level, start, pan)
        if bell:
            for i in (1, 2, 3):
                mix(track, y * level * 0.35**i, start + i * 0.75 * beat, pan * (-1)**i)

    for bar, chord in enumerate(progression.split()):
        notes = CHORDS[chord]
        at = bar * 4
        # Bowed pad with slowly drifting stereo pairs and overlapping releases.
        t = clock(4 * beat + 3.2)
        swell = np.sin(np.pi * np.clip(t / 2.5, 0, 0.5)) ** 2
        swell *= np.cos(np.pi / 2 * np.clip((t - beat * 3.5) / 3.5, 0, 1)) ** 2
        for i, midi in enumerate(notes[:5]):
            f = 440 * 2 ** ((midi - 69) / 12)
            for side in (-1, 1):
                phase = TAU * t * f * (1 + side * 0.002) + 0.35 * tone(t, 0.21 + i / 20)
                wave = np.sin(phase) + 0.21 * np.sin(2 * phase) + 0.08 * np.sin(3 * phase)
                amp = [0.29, 0.16, 0.12, 0.10, 0.09][i] * (1.4 if name == "orbit" else 1)
                mix(track, wave * swell * amp, at * beat, side * (0.26 if i == 0 else 0.85))
        key(at, notes[1], 0.54, -0.27)
        if bar < 22:
            if name == "day":
                steps = [(1, 2), (1.5, 3), (2.75, 4)] if bar % 2 == 0 else [(0.5, 2), (2, 3)]
            elif name == "night":
                steps = [(1.5, 3), (3, 2)] if bar % 3 else [(2.5, 4)]
            else:
                steps = [(k / 2, i) for k, i in enumerate([2, 3, 4, 3, 5, 4, 3, 4])]
                if bar < 4 or bar > 17:
                    steps = steps[::3]
            for offset, i in steps:
                key(at + offset, notes[i], rng.uniform(0.15, 0.30), (-1)**i * 0.55, name == "orbit")
        if bar < 8 or 16 <= bar < 22:
            for k, note in enumerate(melody[bar % 8].split()):
                if note != ".":
                    key(at + k / 2, int(note), 0.62 if k == 0 else 0.47, 0.18, name != "day")
        elif 9 <= bar <= 15:
            # Answer in the middle register, with a high echo.
            key(at + 0.75, notes[3] + 12, 0.42, -0.18, True)
            key(at + 2, notes[4], 0.35, 0.21)
            if bar % 2:
                key(at + 3.5, notes[2] + 24, 0.23, 0.63, True)
    key(88, 74 if name != "night" else 71, 0.6, 0.15, True)

    dry = track.mean(axis=1)
    t = clock(4.8)
    for channel in track.T:
        room = noise(t, 170, 4400) * envelope(t, 0.09, 0.97 if name == "orbit" else 0.63)
        room /= np.linalg.norm(room)
        channel += fftconvolve(dry, room)[:len(dry)] * 0.42
    write(name, track, 0.11, 0.65)


def bubbles(t, count, duration):
    y = np.zeros_like(t)
    a = clock(0.09)
    for _ in range(count):
        f = rng.uniform(320, 1500)
        ping = envelope(a, 0.001, 0.014) * tone(a, f, f * 11)
        mix(y, ping * rng.uniform(0.3, 1), rng.uniform(0, duration))
    return y


def ambience():
    t = clock(14)
    for name in ["wind", "rain", "waves", "deep", "engine", "thunder"]:
        stereo = []
        for side in (-1, 1):
            gust = 0.62 + 0.25 * tone(t, 0.16) + 0.1 * tone(t, 0.3 + side * 0.02)
            if name == "wind":
                y = noise(t, 74, 350) + 0.23 * noise(t, 370, 1260) * gust
                y *= gust
            elif name == "rain":
                y = noise(t, 160, 2400) + 0.37 * noise(t, 1700, 8200)
                a = clock(0.04)
                for _ in range(940):
                    drop = tone(a, rng.uniform(700, 4100), -7600) * envelope(a, 0.0005, 0.005)
                    mix(y, drop * rng.uniform(1, 4), rng.uniform(0, 14))
            elif name == "waves":
                swell = (0.5 - 0.5 * np.cos(TAU * t * 3 / 14 + side / 4)) ** 1.6
                y = (0.4 + swell) * noise(t, 85, 510)
                y += np.roll(swell, RATE // 2) * 0.46 * noise(t, 400, 3700)
            elif name == "deep":
                y = noise(t, 52, 184) * gust + noise(t, 165, 420) * 0.14
                y += bubbles(t, 30, 14) * 0.7
            elif name == "engine":
                y = tone(t, 55) + 0.42 * tone(t, 110 + side * 0.5)
                y += noise(t, 65, 245) * 0.65 + noise(t, 440, 920) * 0.09
            else:
                a = clock(5)
                y = noise(a, 38, 160) * (1 + 0.38 * tone(a, 1.2 + side / 10))
                y += 0.65 * noise(a, 170, 860) * np.exp(-a * 3)
                y *= envelope(a, 0.045, 1.55)
            stereo.append(y)
        x = np.column_stack(stereo)
        if name == "thunder":
            write(name, x, 0.12, 0.08)
        else:
            # Overlap two seconds so the end joins the next sample at the
            # start. The engine tones are phase-aligned, the noise is not.
            n = 2 * RATE
            fade = np.sin(np.linspace(0, np.pi / 2, n))[:, None]
            if name == "engine":
                fade **= 2
            x[:n] = x[-n:] * fade[::-1] + x[:n] * fade
            write(name, x[:-n], 0.12, 0)


def effects():
    # Different attack, resonance and granular tail for each building material.
    for name, freq, low, high, grain in [
        ("stone", 190, 430, 2700, 0.52),
        ("wood", 310, 190, 970, 0.32),
        ("soil", 112, 190, 1300, 1.1),
        ("grass", 123, 650, 4900, 1.4),
        ("sand", 95, 360, 3400, 1.8),
        ("glass", 1140, 1600, 6200, 0.31),
    ]:
        for action in ["step", "tap", "break"]:
            t = clock(0.48 if action == "break" else 0.24)
            foot = action == "step"
            y = noise(t, 68, 215) * envelope(t, 0.004, 0.045)
            y += tone(t, 114, -360) * envelope(t, 0.003, 0.032)
            f = freq * (0.66 if foot else 1)
            length = 0.072 if name == "glass" else 0.026
            body = tone(t, f) + 0.47 * tone(t, f * 2.68) + 0.26 * tone(t, f * 4.12)
            y += body * envelope(t, 0.001, length) * (0.25 if foot else 1.3)
            grit = noise(t, low, high) * grain
            y += grit * envelope(t, 0.003, 0.043 if foot else 0.028)
            for i in range(12 if action == "break" else 3):
                when = rng.uniform(0.025, 0.27 if action == "break" else 0.105)
                fragment = grit * 0.62 + tone(t, freq * rng.uniform(1, 3)) * 0.46
                mix(y, fragment * envelope(t, 0.001, length * 0.6), when)
            write(f"{action}_{name}", y, 0.13, 0.001)

    t = clock(0.64)
    splash = noise(t, 210, 2800) * envelope(t, 0.025, 0.12)
    splash += bubbles(t, 57, 0.43) + noise(t, 84, 430) * envelope(t, 0.012, 0.17)
    write("splash", splash, 0.12)
    for name, pitches in [
        ("select", [740]), ("open", [587, 880]), ("close", [660, 440]),
        ("pickup", [988, 1319]), ("craft", [587, 740, 880, 1175]),
        ("travel", [294, 440, 587, 880, 1319]),
    ]:
        t = clock(len(pitches) * 0.065 + (1.4 if name == "travel" else 0.24))
        y = np.zeros_like(t)
        decay = 0.29 if name == "travel" else 0.035 if name == "select" else 0.065
        for i, f in enumerate(pitches):
            chime = tone(t, f) + tone(t, f * 2.01) * 0.19
            mix(y, chime * envelope(t, 0.004, decay), i * 0.056)
        write(name, y, 0.115, 0.002)
    t = clock(0.46)
    thud = noise(t, 64, 190) * envelope(t, 0.002, 0.052)
    write("hit", thud + noise(t, 650, 3400) * envelope(t, 0.001, 0.025), 0.14, 0.001)
    write("hurt", thud + tone(t, 185, -385) * envelope(t, 0.007, 0.108), 0.14)
    write("jump", noise(t, 190, 940) * envelope(t, 0.05, 0.064), 0.11)
    crunch = noise(t, 420, 3350) * envelope(t, 0.005, 0.052)
    write("eat", crunch + np.roll(crunch, RATE // 6), 0.105)


if __name__ == "__main__":
    for theme in THEMES:
        score(theme)
    rng = np.random.default_rng(5402)
    ambience()
    effects()
