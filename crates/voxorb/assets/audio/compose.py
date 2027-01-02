# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "scipy", "soundfile>=0.13"]
# ///
"""Voxorb score and Foley. See RECORDINGS.md for the optional CC0 source files."""
import argparse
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


def write(name, x, rms, fade=0.012, *, peak=0.69, compression=None):
    n = round(fade * RATE)
    if n:
        ramp = np.sin(np.linspace(0, np.pi / 2, n)) ** 2
        x[:n].T[:] *= ramp
        x[-n:].T[:] *= ramp[::-1]
    x *= min(rms / np.sqrt(np.mean(x ** 2)), peak / np.max(abs(x)))
    with sf.SoundFile(Path(__file__).with_name(name + ".ogg"), "w", RATE,
                      channels=1 if x.ndim == 1 else 2, subtype="VORBIS",
                      compression_level=compression) as out:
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


def ripples(t, count, attack, decay):
    # Vary the level of a broad noise band. Pitched drops stand out as chirps
    # in a loop, even when each one lasts just a few milliseconds.
    levels = np.zeros_like(t)
    a = clock(5 * decay)
    for _ in range(count):
        pulse = envelope(a, attack, decay * rng.uniform(0.45, 1))
        mix(levels, pulse * rng.uniform(0.2, 1), rng.uniform(0, len(t) / RATE))
    return levels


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
                y = noise(t, 180, 1850)
                spray = noise(t, 1250, 5400)
                y += spray * (0.32 + 0.66 * ripples(t, 940, 0.002, 0.011))
            elif name == "waves":
                swell = (0.5 - 0.5 * np.cos(TAU * t * 3 / 14 + side / 4)) ** 1.6
                y = (0.4 + swell) * noise(t, 85, 510)
                y += np.roll(swell, RATE // 2) * 0.46 * noise(t, 400, 3700)
            elif name == "deep":
                y = noise(t, 52, 184) * gust
                current = noise(t, 165, 420)
                y += current * (0.14 + 0.13 * ripples(t, 30, 0.09, 0.38))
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
            if name == "rain":
                # Give the dense rain texture extra bits to avoid Vorbis whistles.
                write(name, x[:-n], 0.102, 0, compression=0.25)
            else:
                write(name, x[:-n], 0.12, 0)


def footstep(t, heel, grit, freq, grain):
    # A padded heel followed by a lighter roll onto the toe. Keep the surface
    # texture, but leave the ringing partials and sharp fragments to the tools.
    y = (heel + 0.69 * tone(t, 108, -215)) * envelope(t, 0.009, 0.046)
    y += tone(t, min(freq * 0.72, 540), -95) * envelope(t, 0.008, 0.038) * 0.48
    y += grit * envelope(t, 0.012, 0.054) * 0.62
    for i in range(3):
        when = rng.uniform(0.046, 0.095)
        weight = rng.uniform(0.24, 0.45)
        toe = np.roll(heel + grit * 0.65, 613 * (i + 1))
        mix(y, toe * weight * envelope(t, 0.009, 0.032), when)
    cutoff = 1050 + 220 * grain
    return sosfilt(butter(4, cutoff, fs=RATE, output="sos"), y)


def tap(t, freq, low, high, grain):
    # A rounded contact and a short material resonance. Save the bright
    # overtones and scattered fragments for the final break.
    base = noise(t, 68, 215)
    y = (base + 0.85 * tone(t, 128, -310)) * envelope(t, 0.006, 0.042)
    f = min(freq * 0.88, 680)
    body = tone(t, f) + 0.24 * tone(t, f * 1.92)
    y += body * envelope(t, 0.004, 0.042 if freq > 1000 else 0.028)
    grit = noise(t, low * 0.62, high * 0.43) * grain ** 0.65
    y += grit * envelope(t, 0.005, 0.032)
    for i in range(3):
        when = rng.uniform(0.018, 0.071)
        tail = np.roll(grit, (i + 1) * 701) * rng.uniform(0.13, 0.32)
        mix(y, tail * envelope(t, 0.006, 0.025), when)
    return sosfilt(butter(4, 1650, fs=RATE, output="sos"), y)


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
        t = clock(0.24)
        heel = noise(t, 68, 215)
        grit = noise(t, low * 0.56, high * 0.38) * grain
        write(f"step_{name}", footstep(t, heel, grit, freq, grain), 0.073)
        write(f"tap_{name}", tap(t, freq, low, high, grain), 0.078, 0.009, peak=0.47)

        t = clock(0.48)
        y = noise(t, 68, 215) * envelope(t, 0.004, 0.045)
        y += tone(t, 114, -360) * envelope(t, 0.003, 0.032)
        length = 0.072 if name == "glass" else 0.026
        body = tone(t, freq) + 0.47 * tone(t, freq * 2.68) + 0.26 * tone(t, freq * 4.12)
        y += body * envelope(t, 0.001, length) * 1.3
        grit = noise(t, low, high) * grain
        y += grit * envelope(t, 0.003, 0.028)
        for _ in range(12):
            when = rng.uniform(0.025, 0.27)
            fragment = grit * 0.62 + tone(t, freq * rng.uniform(1, 3)) * 0.46
            mix(y, fragment * envelope(t, 0.001, length * 0.6), when)
        write(f"break_{name}", y, 0.13, 0.001)

    # A submerged stroke is a muffled rush of water around the listener.
    t = clock(0.64)
    swirl = noise(t, 210, 720) * (0.36 + ripples(t, 57, 0.012, 0.033))
    swim = swirl * envelope(t, 0.084, 0.14)
    swim += noise(t, 75, 310) * envelope(t, 0.060, 0.18)
    write("swim", swim, 0.074, 0.065)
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
    # A slight push-off and a soft rush of cloth, without a high whistle.
    lift = noise(t, 85, 405)
    y = (lift + tone(t, 105, -165)) * envelope(t, 0.012, 0.038)
    y += np.roll(lift, RATE // 9) * envelope(t, 0.064, 0.083) * 0.83
    write("jump", sosfilt(butter(3, 630, fs=RATE, output="sos"), y), 0.061, 0.018)
    crunch = noise(t, 420, 3350) * envelope(t, 0.005, 0.052)
    write("eat", crunch + np.roll(crunch, RATE // 6), 0.105)


def take(folder, source, start, end, speed, low, high, hurt=False):
    x, rate = sf.read(folder / f"{source}.ogg", always_2d=True)
    x = x[round(start * rate):round(end * rate)].mean(axis=1)
    x = sosfilt(butter(4, (low, high), btype="bandpass", fs=rate, output="sos"), x)
    u = np.linspace(0, 1, round(len(x) * RATE / (rate * speed)))
    if hurt:
        u += 0.14 * u * (1 - u)
    x = np.interp(u * (len(x) - 1), np.arange(len(x)), x)
    return np.tanh(x / (3.6 * np.std(x)))


def water_recordings(folder):
    # A soft rush underneath the recorded droplets keeps the stroke audible
    # without raising the sharp splatter, especially when swimming fast.
    for name, source, start, end, speed, cutoff, fade, rms in [
        ("splash", 398032, 0.045, 0.74, 0.72, 1220, 0.040, 0.064),
        ("paddle", 316598, 0.485, 1.05, 0.76, 980, 0.065, 0.055),
    ]:
        water = take(folder, source, start, end, speed, 90, cutoff * 1.8)
        t = clock(len(water) / RATE)
        water += 0.60 * noise(t, 95, 440) * envelope(t, fade, 0.20)
        soft = sosfilt(butter(4, cutoff, fs=RATE, output="sos"), water)
        write(name, soft, rms, fade, peak=0.36)


def forest_recordings(folder):
    # Two short swipes through grass, with the stems tearing just after contact.
    for name, start, end, rate, offset in [
        ("pluck_grass", 2.53, 2.83, 0.83, 0.026),
        ("pluck_grass_alt", 3.67, 3.97, 0.90, 0.008),
    ]:
        swipe = take(folder, 705228, start, end, rate, 160, 2250)
        stems = take(folder, 209758, 0.116, 0.286, rate, 100, 1870)
        mix(swipe, stems * 0.94, offset)
        soft = sosfilt(butter(4, 1540, fs=RATE, output="sos"), swipe)
        write(name, soft, 0.078, 0.018)

    # Split the fall at the first branches sweeping past and at ground contact.
    # The animation controls these onsets, even for a giant tree or a paused fall.
    crack = take(folder, 494071, 0.39, 1.17, 0.86, 105, 2850)
    split = take(folder, 354104, 2.32, 2.61, 0.81, 63, 1420)
    mix(crack, split * 1.2, 0)
    write("tree_crack", crack, 0.098, 0.016)

    crown = take(folder, 637912, 3.59, 4.60, 1.0, 110, 2950)
    groan = take(folder, 494071, 2.67, 3.46, 0.76, 110, 2050)
    mix(crown, groan * 0.39, 0)
    write("tree_crown", crown, 0.092, 0.11)

    impact = take(folder, 494071, 4.565, 6.10, 1.0, 44, 3200)
    branches = take(folder, 637912, 4.84, 5.54, 0.85, 200, 2350)
    mix(impact, branches * 0.45, 0)
    write("tree_impact", impact, 0.125, 0.014)


def frog_recordings(folder):
    # Preserve the natural pulse spacing and decay of complete pond calls.
    # The last short phrase is a separate response, without a pitch sweep.
    for name, start, end in [
        ("frog", 17.10, 17.79),
        ("frog_pair", 14.49, 15.82),
        ("frog_trill", 21.64, 22.73),
        ("frog_short", 46.94, 47.62),
        ("frog_hurt", 53.12, 53.60),
    ]:
        x = take(folder, 428536, start, end, 1., 175, 3250)
        write(name, x, 0.091 if name == "frog_hurt" else 0.078, 0.055, peak=0.47)


def field_recordings(folder):
    # Source IDs and edits refer to the HQ Vorbis versions, not the raw masters.
    # Take a different phrase for the reaction and shorten its pitch contour.
    for name, source, start, end, speed, low, high in [
        ("pig",          567529, 11.53, 12.26, 1.00,  90, 2100),
        ("pig_hurt",     352698,  0.79,  1.32, 1.08, 100, 2300),
        ("sheep",        414541,  1.43,  2.86, 0.97, 110, 3000),
        ("sheep_hurt",   414541,  3.31,  4.25, 1.24, 110, 2600),
        ("cow",          163727,  0.14,  2.42, 0.94,  65, 2200),
        ("cow_hurt",     401636,  1.26,  2.17, 1.16,  90, 2400),
        ("chicken",      456803,  0.06,  1.09, 0.97, 360, 2800),
        ("chicken_hurt", 823065,  5.13,  5.59, 1.04, 320, 2600),
        ("duck",         719115,  0.11,  0.78, 0.93, 160, 2800),
        ("duck_hurt",    456770, 10.85, 11.36, 0.84, 160, 2400),
        ("goose",        204337,  5.98,  7.14, 0.87, 190, 2600),
        ("goose_hurt",   204337,  2.94,  3.55, 1.13, 190, 2600),
    ]:
        hurt = name.endswith("_hurt")
        x = take(folder, source, start, end, speed, low, high, hurt)
        write(name, x, 0.104 if hurt else 0.090, 0.026)


def creature_effects():
    for hurt in (False, True):
        def save(name, sound):
            write(name + ("_hurt" if hurt else ""), sound, 0.104 if hurt else 0.090)

        # Fin flicks, a jet of water and a shell knock instead of voiced calls.
        for name, amount, pitch, size in [
            ("tadpole", 3, 710, 0.31), ("fish", 7, 410, 0.47),
            ("squid", 15, 245, 0.76), ("turtle", 4, 155, 0.63),
        ]:
            t = clock(size * (0.72 if hurt else 1))
            flow = noise(t, pitch * 0.43, pitch * 1.9)
            y = flow * envelope(t, 0.007 if hurt else 0.034, size * 0.23)
            y += bubbles(t, amount, t[-1] * 0.61) * 0.53
            if name == "turtle":
                y += tone(t, 226 if hurt else 165, -90) * envelope(t, 0.005, 0.08)
            if hurt:
                y += noise(t, 105, 650) * envelope(t, 0.006, 0.043)
            save(name, y)

        # Short dolphin chirps and a long, gently gliding whale song.
        for name, length, contour in [
            ("dolphin", 0.43 if hurt else 0.87,
             [1250, 1660, 830, 570] if hurt else [760, 1170, 960, 1480, 1270]),
            ("whale", 0.85 if hurt else 2.9,
             [179, 226, 121, 78] if hurt else [96, 121, 192, 184, 143, 85]),
        ]:
            t = clock(length)
            f = np.interp(t, np.linspace(0, length, len(contour)), contour)
            phase = TAU * np.cumsum(f * (1 + 0.01 * tone(t, 6))) / RATE
            y = np.sin(phase) + 0.22 * np.sin(phase * 2)
            if name == "dolphin":
                y *= (0.5 + 0.5 * tone(t, 5 if hurt else 3)) ** 1.4
            else:
                y += 0.17 * np.sin(phase * 3) + 0.14 * noise(t, 60, 310)
            save(name, y * np.sin(np.pi * t / length) ** (0.56 if hurt else 1.2))

        t = clock(0.48 if hurt else 1.45)
        f = (112 if hurt else 72) + 12 * tone(t, 2.3) - 22 * t + 7 * noise(t, 10, 54)
        phase = TAU * np.cumsum(f) / RATE
        rasp = sum(np.sin(phase * i) / i**0.55 for i in range(1, 13))
        rasp += 0.38 * noise(t, 110, 750)
        save("zombie", rasp * envelope(t, 0.014 if hurt else 0.16, t[-1] * 0.38))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recordings", type=Path, help="Directory containing CC0 recordings")
    args = parser.parse_args()
    if args.recordings:
        water_recordings(args.recordings)
        field_recordings(args.recordings)
        frog_recordings(args.recordings)
        forest_recordings(args.recordings)
        raise SystemExit
    for theme in THEMES:
        score(theme)
    rng = np.random.default_rng(5402)
    ambience()
    effects()
    rng = np.random.default_rng(9217)
    creature_effects()
