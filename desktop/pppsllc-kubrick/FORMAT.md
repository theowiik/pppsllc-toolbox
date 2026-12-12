# The `.vproj` project format

A project file is plain JSON (UTF-8, two-space indentation, a final newline), so any language can read and write it, and diffs and sync conflicts are easy to look at.
It sits in the project folder, and every media path in it is relative to that folder.
The editor writes keys in a fixed order and leaves out values that are at their default, so a file only changes where the edit changed.

A unit test (`format_doc_example_loads` in `src/model.rs`) loads the example below, so it stays correct.

## Example

```json
{
  "format": "video-editor-project",
  "version": 1,
  "name": "Holiday",
  "settings": {
    "width": 1920,
    "height": 1080,
    "fps": {
      "num": 30,
      "den": 1
    },
    "sample_rate": 48000
  },
  "mark_in": 30,
  "mark_out": 240,
  "tracks": [
    {
      "id": 1,
      "kind": "video",
      "enabled": true,
      "locked": false,
      "clips": [
        {
          "id": 6,
          "start": 0,
          "duration": 150,
          "offset": 45,
          "source": {
            "type": "media",
            "path": "Video/beach.mp4"
          },
          "link": 5,
          "props": {
            "zoom": {
              "keys": [
                {
                  "frame": 45,
                  "value": 1.0,
                  "ease": "smooth"
                },
                {
                  "frame": 194,
                  "value": 1.25
                }
              ]
            }
          }
        },
        {
          "id": 9,
          "start": 150,
          "duration": 90,
          "source": {
            "type": "media",
            "path": "Photos/sunset.jpg"
          },
          "transition_in": {
            "kind": "cross_dissolve",
            "duration": 30
          }
        }
      ]
    },
    {
      "id": 2,
      "kind": "video",
      "enabled": true,
      "locked": false,
      "clips": [
        {
          "id": 10,
          "start": 20,
          "duration": 100,
          "source": {
            "type": "text",
            "text": "Day one",
            "font": "display",
            "size": 120.0,
            "color": "#ffffff",
            "align": "center",
            "outline": 0.0,
            "outline_color": "#000000",
            "shadow": true,
            "background": false,
            "background_color": "#000000a0"
          },
          "props": {
            "y": 380.0,
            "opacity": 0.9,
            "fade_in": 10,
            "fade_out": 10
          }
        }
      ]
    },
    {
      "id": 3,
      "kind": "audio",
      "enabled": true,
      "locked": false,
      "clips": [
        {
          "id": 7,
          "start": 0,
          "duration": 150,
          "offset": 45,
          "source": {
            "type": "media",
            "path": "Video/beach.mp4"
          },
          "link": 5,
          "props": {
            "volume": 0.5
          }
        }
      ]
    },
    {
      "id": 4,
      "kind": "audio",
      "enabled": false,
      "locked": false,
      "clips": []
    }
  ],
  "media": {
    "Photos/sunset.jpg": {
      "kind": "image",
      "duration": 0.0,
      "width": 4000,
      "height": 3000,
      "fps": 25.0,
      "has_video": true,
      "has_audio": false,
      "video_codec": "mjpeg"
    },
    "Video/beach.mp4": {
      "kind": "video",
      "duration": 12.5,
      "width": 1920,
      "height": 1080,
      "fps": 30.0,
      "has_video": true,
      "has_audio": true,
      "video_codec": "h264",
      "audio_codec": "aac",
      "audio_rate": 48000,
      "audio_channels": 2
    }
  }
}
```

## Fields

### Top level

| Key | Meaning |
| --- | --- |
| `format` | Always `"video-editor-project"`. |
| `version` | `1` for a single timeline, `2` when the project contains nested timelines. |
| `timelines` | Optional map from timeline IDs to objects containing `tracks`, `mark_in` and `mark_out`. The top-level tracks and marks always hold the main timeline. |
| `timeline_names` | Optional map from timeline IDs to display names. ID `0` names the main timeline. Missing names default to Main Timeline or Timeline followed by the ID. |
| `name` | The project's name. |
| `settings` | `width` and `height` in pixels, `fps` as a fraction (`30000`/`1001` for 29.97), `sample_rate` in Hz. |
| `mark_in`, `mark_out` | Optional in and out points (frames). |
| `tracks` | Video tracks first, V1 (the bottom layer) to the top, then audio tracks A1, A2, …. |
| `media` | What the editor knows about each file the timeline uses, keyed by its path. It lets the timeline show a file's clips at the right length before the file has synced. |

All times are whole frames at `settings.fps`.

### Tracks

`id`, `kind` (`"video"` or `"audio"`), `enabled` (visible or not muted), `locked`, and `clips`, sorted by `start`.
Clips on one track never overlap.

### Clips

| Key | Meaning |
| --- | --- |
| `id` | Unique in the project. |
| `start`, `duration` | Position on the timeline, in frames. |
| `offset` | Where the clip starts inside its content, in frames: the in-point of a media file. Default 0. |
| `source` | What it shows (below). |
| `link` | Clips with the same `link` (usually a video and its sound) are selected, moved and cut together. |
| `props` | Transform and levels (below). |
| `transition_in` | A transition from the clip that ends where this one starts: `kind` and `duration` (frames, centred on the cut). |

`source` is one of:

- `{"type": "media", "path": "Video/a.mp4"}`: a file in the project folder, path relative and `/`-separated on every OS.
- `{"type": "text", …}`: a title: `text`, `font` (`sans`, `sans_bold`, `display`, `condensed`, `serif`, `mono`), `size` (pixels at project size), `color`, `align` (`left`, `center`, `right`), `outline` (width in pixels), `outline_color`, `shadow`, `background`, `background_color`.
- `{"type": "solid", "color": "#1e3c6e"}`: a full-frame colour.
- `{"type": "timeline", "id": 12}` plays the video or audio of timeline 12 according to the containing track.
  All timelines share project settings, media and the ID allocator.
  A child frame is the parent frame minus the clip start plus its offset.
  References must resolve within the project and cannot form cycles.
  The nesting limit is 16 timelines including the main timeline.

Colours are `"#rrggbb"`, or `"#rrggbbaa"` with transparency.

Transition kinds: `cross_dissolve`, `dip_to_black`, `dip_to_white`, `wipe_left`, `wipe_right`, `wipe_up`, `wipe_down`, `push_left`, `push_right`, `zoom`.
Audio tracks only cross-fade.

### Properties and keyframes

| Key | Meaning | Default |
| --- | --- | --- |
| `x`, `y` | Offset of the picture's centre from the frame's centre, in project pixels | 0 |
| `zoom` | Size, 1 = fit to the frame | 1 |
| `rotation` | Degrees, clockwise | 0 |
| `opacity` | 0 to 1 | 1 |
| `volume` | Linear gain (0.5 is about -6 dB) | 1 |
| `fade_in`, `fade_out` | Fade lengths in frames from the clip's edges | 0 |

All of them except the fades can be animated.
An animated value is `{"keys": [...]}` instead of a number.
Each key has a `frame`, a `value`, and optionally an `ease` that shapes the way to the next key: `linear` (the default), `smooth` (eases out and in) or `hold` (jumps at the next key).
Before the first key the value is the first key's, after the last key the last key's.

A key's `frame` counts in the clip's content, like `offset`: timeline frame = `start` − `offset` + `frame`.
So trimming or splitting a clip never moves its animation.

## Files next to it

- `Name.sync-conflict-<date>-<device>.vproj`: a copy Syncthing keeps when two computers changed the project at the same time.
  The editor offers to switch to it or delete it.
- `.Name.vproj.<pid>.tmp`: written while saving and renamed over the project in one step, so readers never see half a file.
