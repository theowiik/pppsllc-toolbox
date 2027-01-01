#!/usr/bin/env python3
"""Turns a DaVinci Resolve project database into a PPPSLLC Kubrick project.

    resolve_import.py Project.db PROJECT_FOLDER OUTPUT.vproj

Reads Resolve's `Project.db` without changing it. Media has to be inside PROJECT_FOLDER.
Needs `ffprobe` and `zstd` on the PATH. What could not be carried over is printed at the end.
Resolve's format is undocumented: the field numbers below come from comparing projects.
"""

import json
import os
import re
import sqlite3
import struct
import subprocess
import sys

TRANSITIONS = {
    "Cross Dissolve": "cross_dissolve",
    "Additive Dissolve": "additive",
    "Non-Additive Dissolve": "non_additive",
    "Heart": "heart",
    "Star": "star",
    "Flip 3D": "flip",
    "Block Glitch": "glitch",
}
# Resolve's composite modes, numbered in the order its scripting API lists them.
BLENDS = {1: "add", 3: "difference", 4: "multiply", 5: "screen", 6: "overlay", 9: "darken", 10: "lighten",
          19: "add", 21: "linear_light"}
lost = []


def varint(b, i):
    shift = value = 0
    while True:
        x = b[i]
        i += 1
        value |= (x & 127) << shift
        shift += 7
        if x < 128:
            return value, i


def message(b):
    """A protobuf message as a list of (field, value); nested messages stay bytes."""
    i, out = 0, []
    while i < len(b):
        key, i = varint(b, i)
        field, wire = key >> 3, key & 7
        if wire == 0:
            value, i = varint(b, i)
        elif wire == 1:
            value, i = struct.unpack("<d", b[i : i + 8])[0], i + 8
        elif wire == 5:
            value, i = struct.unpack("<f", b[i : i + 4])[0], i + 4
        elif wire == 2:
            n, i = varint(b, i)
            value, i = b[i : i + n], i + n
        else:
            raise ValueError("not a protobuf message")
        out.append((field, value))
    return out


def fields(b, number):
    return [v for f, v in message(b) if f == number]


def unpack(b):
    if b[:1] == b"\x81":
        return subprocess.run(["zstd", "-dcq"], input=b[1:], capture_output=True, check=True).stdout
    return b[1:]


def effects(blob):
    """{effect id: {parameter id: raw value message}} of a clip."""
    out = {}
    if not blob or len(blob) < 10:
        return out
    for effect in fields(unpack(blob[8:]), 1):
        params = {}
        for p in fields(effect, 9):
            m = dict(message(p))
            if 3 in m:
                value = dict(message(m[3])).get(1)
                if value:
                    params[m.get(1, 0)] = dict(message(value))
        out.setdefault(fields(effect, 1)[0], {}).update(params)
    return out


def number(params, key, default=0.0):
    v = params.get(key, {})
    return v.get(2, v.get(1, default))


def curve_of(body):
    """The luminance curve of a grade: cubic Bézier anchors and handles, 0 to 1023."""
    found = []

    def walk(b, depth=0):
        try:
            m = message(b)
        except (ValueError, IndexError, struct.error):
            return
        if dict(m).get(1) == 2248148230:
            points = []
            for p in fields(fields(dict(m)[2], 8)[0], 1):
                d = dict(message(p))
                points.append((d.get(1, 0.0), d.get(2, 0.0)))
            found.append(points)
        for _, v in m:
            if isinstance(v, bytes) and depth < 12:
                walk(v, depth + 1)

    walk(unpack(body))
    if not found or len(found[0]) < 5:
        return []
    pts = found[0][1:]
    out = []
    for k in range(0, len(pts) - 3, 3):
        a, b, c, d = pts[k : k + 4]
        for i in range(9):
            t = i / 8
            w = ((1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3)
            x, y = (sum(p[j] * q for p, q in zip((a, b, c, d), w)) / 1023 for j in (0, 1))
            if not out or x > out[-1][0] + 0.002:
                out.append([round(x, 4), round(min(max(y, 0), 1), 4)])
    return out


def title(raw):
    """Text, size and colour of a Basic Title (UTF-16 strings in a binary blob)."""
    end = len(raw)
    strings = []  # (string, the four bytes after it, which are part of its length)
    i = 0
    while i < end - 4:
        n = struct.unpack("<I", raw[i : i + 4])[0]
        if 6 <= n <= 4000 and n % 2 == 0 and i + 4 + n <= end:
            try:
                s = raw[i + 4 : i + n].decode("utf-16-le")
            except UnicodeDecodeError:
                s = ""
            if s and s != "ba`" and all(c.isprintable() or c == "\n" for c in s):
                strings.append((s, raw[i + n : i + 4 + n]))
                i += 4 + n
                continue
        i += 1
    text = strings[0][0] if strings else None
    font = size = None
    if len(strings) > 1:
        font, size = strings[1][0], struct.unpack("<f", strings[1][1])[0]
    color = next((s for s, _ in strings if re.fullmatch(r"#[0-9a-f]{6}", s)), None)
    return text or "Title", size or 96.0, color or "#ffffff", font


def probe(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", path],
        capture_output=True, check=True, text=True,
    ).stdout
    j = json.loads(out)
    info = {"kind": "audio", "duration": float(j["format"].get("duration", 0) or 0),
            "width": 0, "height": 0, "fps": 25.0, "has_video": False, "has_audio": False}
    for s in j["streams"]:
        if s["codec_type"] == "video" and not s.get("disposition", {}).get("attached_pic"):
            w, h = s["width"], s["height"]
            turn = next((d["rotation"] for d in s.get("side_data_list", []) if "rotation" in d), 0)
            if int(turn) % 180:
                w, h = h, w
            a, b = map(int, s["r_frame_rate"].split("/"))
            still = path.lower().endswith((".png", ".jpg", ".jpeg", ".webp"))
            info.update(kind="image" if still else "video", width=w, height=h,
                        fps=25.0 if still else a / b, has_video=True, video_codec=s["codec_name"])
            if still:
                info["duration"] = 0.0
        elif s["codec_type"] == "audio":
            info.update(has_audio=True, audio_codec=s["codec_name"],
                        audio_rate=int(s["sample_rate"]), audio_channels=s["channels"])
    return info


def speed_of(blob):
    """Speed from a retime curve: its first two points give the slope."""
    if not blob or "KeyframesBA".encode("utf-16-be") not in blob:
        return 1.0
    at = blob.find("KeyframesBA".encode("utf-16-be")) + 22
    n = struct.unpack(">I", blob[at + 5 : at + 9])[0]
    pts = []
    for p in fields(blob[at + 10 : at + 9 + n], 1):
        d = dict(message(p))
        pts.append((d.get(1, 0.0), d.get(2, 0.0)))
    if len(pts) == 1:
        pts.insert(0, (0.0, 0.0))
    (x0, y0), (x1, y1) = sorted(pts)[:2]
    return round((y1 - y0) / (x1 - x0), 4)


def frames(v):
    return int(float(str(v or 0).split("|")[0]))


def convert(db, folder):
    con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    con.row_factory = sqlite3.Row
    rows = lambda q, *a: con.execute(q, a).fetchall()  # noqa: E731
    seq = rows("select FrameRate, Resolution from Sm2Sequence")[0]
    fps = struct.unpack("<d", seq["FrameRate"][:8])[0]
    w, h = struct.unpack(">IxxxxI", seq["Resolution"][4:]) if len(seq["Resolution"]) == 16 else (0, 0)
    w, h = (w, h) if 0 < w < 20000 and 0 < h < 20000 else (3840, 2160)
    ids = iter(range(1, 10**9))
    order = {r["DbAssociate"]: r["DbIndex"] for r in rows("select * from Sm2SequenceContainer_Sm2TiTrack")}
    grades = {}
    for r in rows('select t.Sm2TiItem_id i, v.Body b from "ListMgt::LmVersionTable" t join '
                  '"ListMgt::LmVersion" v using("ListMgt::LmVersionTable_id") where v.HasCorrection'):
        grades[r["i"]] = curve_of(r["b"])
    media, tracks, links = {}, [], {}
    origin = min(frames(r[0]) for r in rows("select Start from Sm2TiItem"))
    for t in sorted(rows("select * from Sm2TiTrack"), key=lambda t: (t["Type"], order.get(t["Sm2TiTrack_id"], 0))):
        kind = "video" if t["Type"] == 0 else "audio"
        items = rows("select * from Sm2TiItem where Sm2TiTrack_id=? order by cast(Start as int)", t["Sm2TiTrack_id"])
        if not items:
            continue
        clips = []
        for i in items:
            if i["DbType"] == "Sm2TiTransition":
                continue
            fx = effects(i["EffectFiltersBA"])
            start, dur = frames(i["Start"]), frames(i["Duration"])
            clip = {"id": next(ids), "start": start - origin, "duration": dur}
            props = {}
            if i["DbType"] == "Sm2TiGenerator":
                rich = fx.get(48, {})
                text, size, color, font = title(rich[15][8])
                source = {"type": "text", "text": text, "font": "sans_bold", "size": round(size * h / 1080, 1),
                          "color": color, "shadow": False}
                if 17 in rich:
                    x, y = struct.unpack(">dd", rich[17][7])
                    props["x"], props["y"] = round((x - 0.5) * w, 1), round((0.5 - y) * h, 1)
                if 42 in rich:
                    props["zoom"] = round(number(rich, 42, 1.0), 4)
                name = (font or "").replace(" ", "")
                # 06-fonts is what older project folders call it.
                local = next((f"{d}/{f}" for d in ("fonts", "06-fonts") if os.path.isdir(os.path.join(folder, d))
                              for f in sorted(os.listdir(os.path.join(folder, d)))
                              if name and f.lower().startswith(name.lower())), None)
                if local:
                    source["font_file"] = local
                elif font:
                    lost.append(f"font {font!r} for title {text!r}: put it in fonts/")
            else:
                path = i["MediaFilePath"]
                rel = os.path.relpath(path, folder)
                if rel.startswith(".."):
                    lost.append(f"{path} is outside the project folder")
                    continue
                if rel not in media:
                    media[rel] = probe(path)
                source = {"type": "media", "path": rel}
                if media[rel]["kind"] != "image":
                    if frames(i["In"]):
                        clip["offset"] = frames(i["In"])
                    speed = speed_of(i["MediaTimemapBA"])
                    if speed != 1:
                        clip["speed"] = speed
                    if media[rel]["has_video"] and media[rel]["has_audio"]:
                        clip["link"] = links.setdefault((start, dur, rel), next(ids))
                xf = fx.get(4, {})
                if 42 in xf:
                    props["zoom"] = round(number(xf, 42, 1.0), 4)
            level = fx.get(124, {})
            if 95 in level:
                db_gain = number(level, 95)
                props["volume"] = 0.0 if db_gain <= -90 else round(10 ** (db_gain / 20), 4)
            for effect, a, b in ((124, 97, 98), (72, 137, 138)):
                for name, key in (("fade_in", a), ("fade_out", b)):
                    v = int(number(fx.get(effect, {}), key))
                    if v:
                        props[name] = v
            if 126 in fx:
                lost.append(f"equalizer on {i['Name']} at frame {start - origin}")
            mode = fx.get(2, {}).get(0, {}).get(4, 0)
            if mode in BLENDS:
                props["blend"] = BLENDS[mode]
            elif mode:
                lost.append(f"composite mode {mode} on {i['Name']} at frame {start - origin}")
            if grades.get(i["Sm2TiItem_id"]):
                props["color"] = {"curve": grades[i["Sm2TiItem_id"]]}
            clip["source"] = source
            if props:
                clip["props"] = props
            clips.append(clip)
        for i in items:
            if i["DbType"] != "Sm2TiTransition":
                continue
            start, dur = frames(i["Start"]) - origin, frames(i["Duration"])
            kind_name = TRANSITIONS.get(i["Name"], "cross_dissolve")
            if i["Name"] not in TRANSITIONS:
                lost.append(f"transition {i['Name']} became a cross dissolve")
            inside = [c for c in clips if start <= c["start"] <= start + dur]
            cut = next((c for c in inside if any(p["start"] + p["duration"] == c["start"] for p in clips)), None)
            if cut:
                cut["transition_in"] = {"kind": kind_name, "duration": dur}
            elif inside:
                inside[0].setdefault("props", {})["fade_in"] = dur // 2
                lost.append(f"transition {i['Name']} at {start} has no clip before it: became a fade in")
        tracks.append({"id": next(ids), "kind": kind, "enabled": True, "locked": False, "clips": clips})
    num, den = (int(fps), 1) if fps == int(fps) else (round(fps * 1001), 1001)
    return {"format": "video-editor-project", "version": 3, "name": "",
            "settings": {"width": w, "height": h, "fps": {"num": num, "den": den}, "sample_rate": 48000},
            "tracks": tracks, "media": dict(sorted(media.items()))}


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    db, folder, output = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3]
    project = convert(db, folder)
    project["name"] = os.path.splitext(os.path.basename(output))[0]
    with open(output, "w", encoding="utf-8") as f:
        json.dump(project, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print(f"{sum(len(t['clips']) for t in project['tracks'])} clips on {len(project['tracks'])} tracks")
    for line in lost:
        print("not carried over exactly:", line)
