//! What keeps old project files working: the steps that bring every older format version up to
//! date, the check for things this version doesn't know, and the record of which build saved a
//! file. `FORMAT.md` documents the format itself.

use crate::model::FORMAT_VERSION;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `MIGRATIONS[n]` turns a version `n + 1` file into version `n + 2`. Never remove or change a
/// step: together they are what opens every project ever saved.
const MIGRATIONS: [fn(&mut Value); FORMAT_VERSION as usize - 1] = [
    // 2 added nested timelines, in keys that are optional.
    |_| {},
    // 3 added speed, blend modes, colour, effects, low-pass and font files, also optional.
    // (Some development builds wrote those into files marked 1 or 2, which this keeps.)
    |_| {},
];

/// The format version of a parsed project file. Files without one count as the first.
pub fn version(file: &Value) -> u64 {
    file.get("version")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1)
}

/// Brings a parsed project file up to [`FORMAT_VERSION`]. Only changes `file`, never the disk.
pub fn migrate(file: &mut Value) -> anyhow::Result<()> {
    let from = version(file);
    if from > FORMAT_VERSION as u64 {
        anyhow::bail!(
            "made by a newer version of PPPSLLC Kubrick (format version {from}); update to open it"
        );
    }
    for step in &MIGRATIONS[from as usize - 1..] {
        step(file);
    }
    file["version"] = FORMAT_VERSION.into();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Unknown fields

/// Fields of an up-to-date project file that this version doesn't know, such as
/// `clips.sparkle`. Saving would lose them, so such a project opens read-only.
pub fn unknown_fields(file: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let out = &mut found;
    known(
        out,
        "",
        file,
        &[
            "format",
            "version",
            "saved_with",
            "timelines",
            "timeline_names",
            "name",
            "settings",
            "mark_in",
            "mark_out",
            "tracks",
            "media",
        ],
    );
    let settings = &file["settings"];
    known(
        out,
        "settings.",
        settings,
        &["width", "height", "fps", "sample_rate"],
    );
    known(out, "settings.fps.", &settings["fps"], &["num", "den"]);
    for info in values(&file["media"]) {
        known(
            out,
            "media.",
            info,
            &[
                "kind",
                "duration",
                "width",
                "height",
                "fps",
                "has_video",
                "has_audio",
                "rotation",
                "video_codec",
                "audio_codec",
                "audio_rate",
                "audio_channels",
            ],
        );
    }
    tracks(out, &file["tracks"]);
    for timeline in values(&file["timelines"]) {
        known(
            out,
            "timelines.",
            timeline,
            &["tracks", "mark_in", "mark_out"],
        );
        tracks(out, &timeline["tracks"]);
    }
    found.sort();
    found.dedup();
    found
}

fn known(out: &mut Vec<String>, at: &str, object: &Value, keys: &[&str]) {
    for key in object.as_object().into_iter().flat_map(|o| o.keys()) {
        if !keys.contains(&key.as_str()) {
            out.push(format!("{at}{key}"));
        }
    }
}

/// The values of an object or the items of an array.
fn values(v: &Value) -> Vec<&Value> {
    match v {
        Value::Object(o) => o.values().collect(),
        Value::Array(a) => a.iter().collect(),
        _ => Vec::new(),
    }
}

fn tracks(out: &mut Vec<String>, tracks: &Value) {
    for track in values(tracks) {
        known(
            out,
            "tracks.",
            track,
            &["id", "kind", "enabled", "locked", "clips"],
        );
        for clip in values(&track["clips"]) {
            known(
                out,
                "clips.",
                clip,
                &[
                    "id",
                    "start",
                    "duration",
                    "offset",
                    "speed",
                    "source",
                    "link",
                    "props",
                    "transition_in",
                ],
            );
            known(
                out,
                "transition_in.",
                &clip["transition_in"],
                &["kind", "duration"],
            );
            let source: &[&str] = match clip["source"]["type"].as_str() {
                Some("media") => &["type", "path"],
                Some("timeline") => &["type", "id"],
                Some("solid") => &["type", "color"],
                _ => &[
                    "type",
                    "text",
                    "font",
                    "font_file",
                    "size",
                    "color",
                    "align",
                    "outline",
                    "outline_color",
                    "shadow",
                    "background",
                    "background_color",
                ],
            };
            known(out, "source.", &clip["source"], source);
            props(out, &clip["props"]);
        }
    }
}

fn props(out: &mut Vec<String>, props: &Value) {
    let animated = [
        "x", "y", "zoom", "rotation", "opacity", "volume", "low_pass",
    ];
    let plain = ["fade_in", "fade_out", "blend", "color", "effects"];
    known(out, "props.", props, &[&animated[..], &plain].concat());
    for name in animated {
        keyframes(out, &props[name]);
    }
    known(
        out,
        "color.",
        &props["color"],
        &["gain", "gamma", "contrast", "curve", "saturation", "hue"],
    );
    for effect in values(&props["effects"]) {
        known(out, "effects.", effect, &["kind", "amount"]);
        keyframes(out, &effect["amount"]);
    }
}

fn keyframes(out: &mut Vec<String>, value: &Value) {
    known(out, "animation.", value, &["keys"]);
    for key in values(&value["keys"]) {
        known(out, "keys.", key, &["frame", "value", "ease"]);
    }
}

// ---------------------------------------------------------------------------------------------
// Which build saved a file

/// The build that last saved a project, so the same one can be found again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWith {
    pub version: String,
    /// The git commit it was built from, ending in `-dirty` if that had uncommitted changes.
    pub commit: String,
    pub ffmpeg: String,
    /// Operating system and processor, such as `linux-x86_64`.
    pub platform: String,
}

impl SavedWith {
    /// This build.
    pub fn current() -> Self {
        // SAFETY: returns a static, NUL-terminated string.
        let ffmpeg = unsafe { std::ffi::CStr::from_ptr(ffmpeg_next::ffi::av_version_info()) };
        SavedWith {
            version: env!("CARGO_PKG_VERSION").into(),
            commit: env!("KUBRICK_COMMIT").into(),
            ffmpeg: ffmpeg.to_string_lossy().into_owned(),
            platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        }
    }

    /// `0.4.0 (1a2b3c4d5e)`, for showing to people.
    pub fn label(&self) -> String {
        let (hash, dirty) = match self.commit.strip_suffix("-dirty") {
            Some(hash) => (hash, ", changed"),
            None => (self.commit.as_str(), ""),
        };
        match hash.get(..10).unwrap_or(hash) {
            "" => self.version.clone(),
            short => format!("{} ({short}{dirty})", self.version),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    /// Real project files, one or more per format version. They are frozen: never edit one to
    /// make a test pass, and add one for every new version.
    const FROZEN: [(&str, &str); 4] = [
        ("v1", include_str!("../tests/projects/v1.vproj")),
        // A development build's file: marked 1, with fields that came with 3.
        ("v1-dev", include_str!("../tests/projects/v1-dev.vproj")),
        ("v2", include_str!("../tests/projects/v2.vproj")),
        ("v3", include_str!("../tests/projects/v3.vproj")),
    ];

    /// Panics if something in `old` is gone or different in `new`.
    fn assert_kept(old: &Value, new: &Value, at: &str) {
        match old {
            Value::Object(o) => {
                for (k, v) in o {
                    if !(at.is_empty() && matches!(k.as_str(), "version" | "saved_with")) {
                        assert_kept(v, &new[k], &format!("{at}/{k}"));
                    }
                }
            }
            Value::Array(a) => {
                assert_eq!(Some(a.len()), new.as_array().map(Vec::len), "{at}");
                for (i, v) in a.iter().enumerate() {
                    assert_kept(v, &new[i], &format!("{at}/{i}"));
                }
            }
            _ => assert_eq!(old, new, "{at}"),
        }
    }

    #[test]
    fn every_frozen_project_opens_without_losing_anything() {
        for (name, text) in FROZEN {
            let p = Project::from_json(text, Path::new("/p"))
                .unwrap_or_else(|e| panic!("{name} no longer opens: {e:#}"));
            assert_eq!(p.problems, Vec::<String>::new(), "{name}");
            let old: Value = serde_json::from_str(text).unwrap();
            let new: Value = serde_json::from_str(&p.to_json()).unwrap();
            assert_kept(&old, &new, "");
        }
        let newest = FROZEN
            .iter()
            .map(|(_, t)| version(&serde_json::from_str(t).unwrap()))
            .max();
        assert_eq!(
            newest,
            Some(FORMAT_VERSION as u64),
            "add a frozen project for the new format version"
        );
    }

    /// Every field there is, written out without `..` so a new one doesn't compile until it is
    /// added here, and then fails until [`unknown_fields`] knows it.
    #[test]
    fn knows_every_field_it_writes() {
        let anim = Anim {
            value: 0.5,
            keys: vec![Key {
                frame: 1,
                value: 0.5,
                ease: Ease::Smooth,
            }],
        };
        let props = ClipProps {
            x: anim.clone(),
            y: anim.clone(),
            zoom: anim.clone(),
            rotation: anim.clone(),
            opacity: anim.clone(),
            volume: anim.clone(),
            fade_in: 1,
            fade_out: 1,
            blend: Blend::Add,
            color: ColorAdjust {
                gain: 2.0,
                gamma: 2.0,
                contrast: 2.0,
                curve: vec![[0.0, 1.0]],
                saturation: 2.0,
                hue: 2.0,
            },
            effects: vec![Effect {
                kind: EffectKind::Blur,
                amount: anim.clone(),
            }],
            low_pass: anim,
        };
        let text = TextStyle {
            text: "a".into(),
            font: FontFace::Mono,
            size: 1.0,
            color: [1; 4],
            align: TextAlign::Left,
            outline: 1.0,
            outline_color: [1; 4],
            shadow: true,
            background: true,
            background_color: [1; 4],
            font_file: Some("fonts/a.ttf".into()),
        };
        let sources = [
            ClipSource::Media {
                path: "videos/a.mp4".into(),
            },
            ClipSource::Timeline { id: 50 },
            ClipSource::Text(text),
            ClipSource::Solid { color: [1; 4] },
        ];
        let clips = (1..)
            .zip(sources)
            .map(|(id, source)| Clip {
                id,
                start: id as i64 * 10,
                duration: 10,
                offset: 1,
                speed: 2.0,
                source,
                link: Some(9),
                props: props.clone(),
                transition_in: Some(Transition {
                    kind: TransitionKind::Heart,
                    duration: 2,
                }),
            })
            .collect();
        let track = Track {
            id: 20,
            kind: TrackKind::Video,
            enabled: true,
            locked: true,
            clips,
        };
        let info = MediaInfo {
            kind: MediaKind::Video,
            duration: 1.0,
            width: 1,
            height: 1,
            fps: 1.0,
            has_video: true,
            has_audio: true,
            rotation: 90,
            video_codec: "a".into(),
            audio_codec: "a".into(),
            audio_rate: 1,
            audio_channels: 1,
        };
        let p = Project {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            saved_with: Some(SavedWith::current()),
            timelines: BTreeMap::from([(
                50,
                Timeline {
                    tracks: vec![track.clone()],
                    mark_in: Some(1),
                    mark_out: Some(2),
                },
            )]),
            timeline_names: BTreeMap::from([(0, "a".into())]),
            active: 0,
            name: "a".into(),
            settings: ProjectSettings {
                width: 1,
                height: 1,
                fps: Fps::new(30, 1),
                sample_rate: 1,
            },
            mark_in: Some(1),
            mark_out: Some(2),
            tracks: vec![track],
            media: BTreeMap::from([("videos/a.mp4".into(), info)]),
            next_id: 100,
            root: PathBuf::new(),
            problems: Vec::new(),
        };
        let file = serde_json::from_str(&p.to_file()).unwrap();
        assert_eq!(unknown_fields(&file), Vec::<String>::new());
    }

    #[test]
    fn projects_it_does_not_fully_understand_are_not_writable() {
        let (_, text) = FROZEN[3];
        let open = |change: fn(&mut Value)| {
            let mut file: Value = serde_json::from_str(text).unwrap();
            change(&mut file);
            Project::from_json(&file.to_string(), Path::new("/p"))
        };
        assert!(open(|f| f["version"] = 99.into()).is_err());
        let p = open(|f| f["tracks"][0]["clips"][0]["sparkle"] = 1.into()).unwrap();
        assert!(p.problems[0].contains("clips.sparkle"), "{:?}", p.problems);
        for path in ["../a.mp4", "/home/a.mp4", "C:/a.mp4", "\\\\nas\\a.mp4"] {
            let mut file: Value = serde_json::from_str(text).unwrap();
            file["tracks"][0]["clips"][0]["source"]["path"] = path.into();
            let p = Project::from_json(&file.to_string(), Path::new("/p")).unwrap();
            assert!(p.problems[0].contains(path), "{:?}", p.problems);
        }
    }

    #[test]
    fn files_record_their_build() {
        let p = Project::new();
        let back = Project::from_json(&p.to_file(), Path::new("/p")).unwrap();
        assert_eq!(back.saved_with, Some(SavedWith::current()));
        // The record alone is no change to the project.
        assert_eq!(back.to_json(), p.to_json());
        let saved = SavedWith {
            version: "0.4.0".into(),
            commit: "1234567890abcdef-dirty".into(),
            ..Default::default()
        };
        assert_eq!(saved.label(), "0.4.0 (1234567890, changed)");
    }
}
