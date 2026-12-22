//! The terminal beside the board: narrowing it while the board is open, and giving its width
//! back when the board closes.
//!
//! The width a terminal had before its board opened is kept in a note per window, so it survives
//! the toggle command that wrote it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use board_core::state_directory::LAYOUTS;
use board_desktop::umbriel::{Umbriel, UmbrielError, jq_text};
use serde_json::Value;

/// Share of the screen width the terminal keeps while its board is open. The umbriel config
/// opens the board as a column of the remaining width.
const TERMINAL_EXTENT: f64 = 0.75;
const NOTE_MAX_AGE_DAYS: u64 = 30;
const DAY: Duration = Duration::from_hours(24);
/// How long a window gets to redraw at the size it was asked to take.
const RESIZE_DEADLINE: Duration = Duration::from_secs(1);
const RESIZE_POLL: Duration = Duration::from_millis(15);

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error(transparent)]
    Umbriel(#[from] UmbrielError),
    #[error("{operation} {}: {source}", .path.display())]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot work out the extent of window {window}: {what} is not a number")]
    NotMeasurable { window: String, what: &'static str },
}

impl LayoutError {
    fn io(operation: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            operation,
            path: path.to_owned(),
            source,
        }
    }
}

fn layout_file(state_dir: &Path, id: &str) -> PathBuf {
    state_dir.join(LAYOUTS).join(format!("{id}.json"))
}

/// Umbriel resizes only the focused window, so sizing a window focuses it first.
fn set_extent(umbriel: &Umbriel, id: &str, extent: &str) -> Result<(), UmbrielError> {
    umbriel.msg(["window-focus", id])?;
    umbriel.msg(["window-set-primary-extent", extent])
}

fn window_width(umbriel: &Umbriel, id: &str) -> Result<f64, LayoutError> {
    first_matching(&umbriel.windows()?, |window| {
        jq_text(window.get("id").unwrap_or(&Value::Null)) == id
    })
    .and_then(|window| window.get("w")?.as_f64())
    .ok_or_else(|| LayoutError::NotMeasurable {
        window: id.to_owned(),
        what: "its width",
    })
}

/// The width of a window that was `before` pixels wide, once it has taken the size it was since
/// asked to take.
///
/// Umbriel reports the width a window last drew itself at, which trails a resize until the
/// window redraws. The window has caught up when its width has left `before` and stopped
/// changing. A window still `before` pixels wide after `deadline` was asked for the width it
/// already had.
fn width_after_resize(
    umbriel: &Umbriel,
    id: &str,
    before: f64,
    deadline: Duration,
) -> Result<f64, LayoutError> {
    let same = |a: f64, b: f64| (a - b).abs() < 0.5;
    let give_up = Instant::now() + deadline;
    let mut width = window_width(umbriel, id)?;
    while Instant::now() < give_up {
        sleep(RESIZE_POLL);
        let next = window_width(umbriel, id)?;
        let caught_up = same(next, width) && !same(next, before);
        width = next;
        if caught_up {
            break;
        }
    }
    Ok(width)
}

/// The extent a window had when it was `width` pixels wide on `output`, before it was resized to
/// [`TERMINAL_EXTENT`].
///
/// Umbriel reports a window's width in pixels but takes it as a fraction of the strip, and the
/// two differ by the gap and border around the window. That difference is read off the window
/// once it has a known fraction, which gives the fraction it had at its earlier width.
fn extent_at_width(
    umbriel: &Umbriel,
    id: &str,
    width: f64,
    output: &str,
) -> Result<f64, LayoutError> {
    let not_measurable = |what| LayoutError::NotMeasurable {
        window: id.to_owned(),
        what,
    };
    let gap: f64 = serde_json::from_str(&umbriel.config_get("layout.gap")?)
        .map_err(|_| not_measurable("layout.gap"))?;
    let now = width_after_resize(umbriel, id, width, RESIZE_DEADLINE)?;
    let usable = first_matching(&umbriel.outputs()?, |candidate| {
        candidate.get("name").and_then(Value::as_str) == Some(output)
    })
    .and_then(|found| found.get("usable_area")?.get("width")?.as_f64())
    .ok_or_else(|| not_measurable("the usable width of its output"))?;
    let strip = usable - gap;
    if strip == 0.0 {
        return Err(not_measurable("the width of the strip"));
    }
    Ok((width + TERMINAL_EXTENT * strip - now) / strip)
}

/// The first of the items of an array, or the values of an object, that `matches`.
fn first_matching(value: &Value, matches: impl Fn(&Value) -> bool) -> Option<&Value> {
    match value {
        Value::Array(items) => items.iter().find(|item| matches(item)),
        Value::Object(object) => object.values().find(|item| matches(item)),
        _ => None,
    }
}

/// jq's idea of true: everything except `null` and `false`.
fn is_truthy(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
}

/// A number the way `jq` prints it: an integer without a decimal point, anything else as the
/// shortest text that reads back as the same number.
fn jq_number(number: f64) -> String {
    let text = Value::from(number).to_string();
    match text.strip_suffix(".0") {
        Some(integer) => integer.to_owned(),
        None => text,
    }
}

/// Narrows the session's terminal so the board fits beside it, and notes the width to give back
/// when the board closes. A note already there is from a board closed by other means than the
/// toggle, and still holds the width from before any board. A terminal outside the tiled strip
/// keeps its size.
///
/// # Errors
///
/// Returns [`LayoutError`] when umbriel fails or the note cannot be written.
pub fn make_room_beside(
    umbriel: &Umbriel,
    state_dir: &Path,
    id: &str,
    windows: &[Value],
) -> Result<(), LayoutError> {
    let window = windows
        .iter()
        .find(|window| jq_text(window.get("id").unwrap_or(&Value::Null)) == id)
        .unwrap_or(&Value::Null);
    // A window that does not say what its scratchpad is counts as being in one.
    let in_scratchpad = window.get("scratchpad") != Some(&Value::from(""));
    if is_truthy(window.get("floating")) || is_truthy(window.get("fullscreen")) || in_scratchpad {
        return Ok(());
    }
    set_extent(umbriel, id, &jq_number(TERMINAL_EXTENT))?;
    let note = layout_file(state_dir, id);
    if note.exists() {
        return Ok(());
    }
    let dir = state_dir.join(LAYOUTS);
    fs::create_dir_all(&dir).map_err(LayoutError::io("cannot create", &dir))?;
    delete_old_notes(&dir)?;
    let content =
        if is_truthy(window.get("maximized")) {
            "{\"maximized\": true}\n".to_owned()
        } else {
            let width = window.get("w").and_then(Value::as_f64).ok_or_else(|| {
                LayoutError::NotMeasurable {
                    window: id.to_owned(),
                    what: "its width",
                }
            })?;
            let output = jq_text(window.get("output").unwrap_or(&Value::Null));
            let extent = extent_at_width(umbriel, id, width, &output)?;
            format!("{{\n  \"extent\": {}\n}}\n", jq_number(extent))
        };
    fs::write(&note, content).map_err(LayoutError::io("cannot write", &note))
}

/// Deletes the notes untouched for more than [`NOTE_MAX_AGE_DAYS`] whole days: those of windows
/// that were closed with their board open.
fn delete_old_notes(dir: &Path) -> Result<(), LayoutError> {
    let entries = fs::read_dir(dir).map_err(LayoutError::io("cannot list", dir))?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok());
        if age.is_some_and(|age| age.as_secs() / DAY.as_secs() > NOTE_MAX_AGE_DAYS) {
            remove_note(&path)?;
        }
    }
    Ok(())
}

fn remove_note(path: &Path) -> Result<(), LayoutError> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(LayoutError::io("cannot remove", path)(error))
        }
        _ => Ok(()),
    }
}

/// Gives the terminals in `windows` the width they had before their board opened.
///
/// # Errors
///
/// Returns [`LayoutError`] when umbriel fails or a note cannot be read or removed.
pub fn restore_terminals(
    umbriel: &Umbriel,
    state_dir: &Path,
    windows: &[Value],
) -> Result<(), LayoutError> {
    for window in windows {
        let id = jq_text(window.get("id").unwrap_or(&Value::Null));
        let path = layout_file(state_dir, &id);
        if !path.exists() {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(LayoutError::io("cannot read", &path))?;
        let note: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if is_truthy(note.get("maximized")) {
            umbriel.msg(["window-focus", id.as_str()])?;
            if jq_text(window.get("maximized").unwrap_or(&Value::Null)) != "true" {
                umbriel.msg(["window-toggle-maximize"])?;
            }
        } else {
            let extent = match note.get("extent") {
                Some(Value::Number(number)) => number
                    .as_f64()
                    .map_or_else(|| number.to_string(), jq_number),
                other => other.unwrap_or(&Value::Null).to_string(),
            };
            set_extent(umbriel, &id, &extent)?;
        }
        remove_note(&path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use board_desktop::umbriel::test_support::StubUmbriel;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn tiled(id: &str) -> Value {
        json!({
            "id": id, "w": 600, "output": "DP-1", "scratchpad": "",
            "floating": false, "fullscreen": false, "maximized": false,
        })
    }

    /// A stub whose tiled window `w1` is 900 pixels wide on an output 1928 pixels wide.
    fn measuring_stub() -> StubUmbriel {
        StubUmbriel::new()
            .reply("config", "8\n")
            .reply("windows", r#"{"ok": [{"id": "w1", "w": 900}]}"#)
            .reply(
                "outputs",
                r#"[{"name": "DP-0", "usable_area": {"width": 1}},
                    {"name": "DP-1", "usable_area": {"width": 1928}}]"#,
            )
    }

    fn note_text(state: &TempDir, id: &str) -> String {
        fs::read_to_string(layout_file(state.path(), id)).expect("note exists")
    }

    fn write_note(state: &TempDir, id: &str, content: &str) {
        let path = layout_file(state.path(), id);
        fs::create_dir_all(path.parent().expect("a directory")).expect("dir is created");
        fs::write(path, content).expect("note is written");
    }

    #[test]
    fn numbers_print_the_way_jq_prints_them() {
        let cases = [
            (0.75, "0.75"),
            (1.0, "1"),
            (0.0, "0"),
            (-2.0, "-2"),
            (0.593_75, "0.59375"),
            (1.0 / 3.0, "0.3333333333333333"),
            (100_000.0, "100000"),
            (f64::NAN, "null"),
        ];

        for (number, text) in cases {
            assert_eq!(jq_number(number), text, "for {number}");
        }
    }

    #[test]
    fn the_extent_at_a_width_is_read_off_the_current_one() {
        let stub = measuring_stub();

        let extent = extent_at_width(&stub.client(), "w1", 600.0, "DP-1").expect("measured");

        // strip 1920: (600 + 0.75 * 1920 - 900) / 1920
        assert!((extent - 0.593_75).abs() < f64::EPSILON, "{extent}");
        assert_eq!(
            stub.calls(),
            [
                "config get layout.gap",
                "windows --json",
                "windows --json",
                "outputs --json"
            ]
        );
    }

    #[test]
    fn a_window_that_has_not_redrawn_yet_is_waited_for() {
        let stub = StubUmbriel::new()
            .reply("windows", r#"[{"id": "w1", "w": 600}]"#)
            .reply_after_first("windows", r#"[{"id": "w1", "w": 900}]"#);

        let width = width_after_resize(&stub.client(), "w1", 600.0, Duration::from_secs(10))
            .expect("measured");

        assert!((width - 900.0).abs() < f64::EPSILON, "{width}");
        assert_eq!(stub.calls().len(), 3, "the new width is seen twice");
    }

    #[test]
    fn a_window_that_keeps_its_width_is_measured_at_it() {
        let stub = StubUmbriel::new().reply("windows", r#"[{"id": "w1", "w": 600}]"#);

        let width = width_after_resize(&stub.client(), "w1", 600.0, Duration::from_millis(40))
            .expect("measured");

        assert!((width - 600.0).abs() < f64::EPSILON, "{width}");
    }

    #[test]
    fn an_extent_that_cannot_be_measured_is_an_error() {
        let unknown_window = measuring_stub();
        let unknown_output = measuring_stub();
        let bad_gap = measuring_stub().reply("config", "wide\n");

        assert!(matches!(
            extent_at_width(&unknown_window.client(), "w9", 600.0, "DP-1"),
            Err(LayoutError::NotMeasurable { .. })
        ));
        assert!(matches!(
            extent_at_width(&unknown_output.client(), "w1", 600.0, "HDMI-1"),
            Err(LayoutError::NotMeasurable { .. })
        ));
        assert!(matches!(
            extent_at_width(&bad_gap.client(), "w1", 600.0, "DP-1"),
            Err(LayoutError::NotMeasurable { .. })
        ));
    }

    #[test]
    fn a_tiled_terminal_is_narrowed_and_its_extent_noted() {
        let stub = measuring_stub();
        let state = TempDir::new().expect("temp dir");

        make_room_beside(&stub.client(), state.path(), "w1", &[tiled("w1")]).expect("room is made");

        assert_eq!(
            stub.calls()[..2],
            ["msg window-focus w1", "msg window-set-primary-extent 0.75"]
        );
        assert_eq!(note_text(&state, "w1"), "{\n  \"extent\": 0.59375\n}\n");
    }

    #[test]
    fn a_maximized_terminal_is_noted_as_maximized() {
        let stub = measuring_stub();
        let state = TempDir::new().expect("temp dir");
        let mut window = tiled("w1");
        window["maximized"] = json!(true);

        make_room_beside(&stub.client(), state.path(), "w1", &[window]).expect("room is made");

        assert_eq!(note_text(&state, "w1"), "{\"maximized\": true}\n");
        assert_eq!(stub.calls().len(), 2, "nothing is measured");
    }

    #[test]
    fn a_terminal_outside_the_strip_keeps_its_size() {
        let state = TempDir::new().expect("temp dir");
        let mut floating = tiled("w1");
        floating["floating"] = json!(true);
        let mut fullscreen = tiled("w1");
        fullscreen["fullscreen"] = json!(true);
        let mut scratchpad = tiled("w1");
        scratchpad["scratchpad"] = json!("term");
        let mut unsaid = tiled("w1");
        unsaid
            .as_object_mut()
            .expect("an object")
            .remove("scratchpad");

        for window in [floating, fullscreen, scratchpad, unsaid] {
            let stub = measuring_stub();

            make_room_beside(&stub.client(), state.path(), "w1", &[window]).expect("no error");

            assert_eq!(stub.calls(), Vec::<String>::new());
        }
        assert!(!state.path().join("layouts").exists());
    }

    #[test]
    fn a_note_that_is_there_already_is_kept() {
        let stub = measuring_stub();
        let state = TempDir::new().expect("temp dir");
        write_note(&state, "w1", "{\"extent\": 0.5}\n");

        make_room_beside(&stub.client(), state.path(), "w1", &[tiled("w1")]).expect("room is made");

        assert_eq!(note_text(&state, "w1"), "{\"extent\": 0.5}\n");
        assert_eq!(
            stub.calls().len(),
            2,
            "the terminal is narrowed all the same"
        );
    }

    #[test]
    fn notes_untouched_for_over_thirty_whole_days_are_deleted() {
        let stub = measuring_stub();
        let state = TempDir::new().expect("temp dir");
        let age = |days: u64, hours: u64| {
            SystemTime::now() - Duration::from_secs(days * 24 * 3600 + hours * 3600)
        };
        let cases = [
            ("stale", age(31, 0), false),
            ("old", age(30, 23), true),
            ("fresh", age(1, 0), true),
        ];
        for (id, modified, _) in cases {
            write_note(&state, id, "{}");
            File::options()
                .write(true)
                .open(layout_file(state.path(), id))
                .expect("note opens")
                .set_modified(modified)
                .expect("mtime is set");
        }
        fs::write(state.path().join("layouts/stale.txt"), "").expect("file is written");
        File::options()
            .write(true)
            .open(state.path().join("layouts/stale.txt"))
            .expect("file opens")
            .set_modified(age(90, 0))
            .expect("mtime is set");

        make_room_beside(&stub.client(), state.path(), "w1", &[tiled("w1")]).expect("room is made");

        for (id, _, kept) in cases {
            assert_eq!(layout_file(state.path(), id).exists(), kept, "{id}");
        }
        assert!(state.path().join("layouts/stale.txt").exists());
        assert!(layout_file(state.path(), "w1").exists());
    }

    #[test]
    fn terminals_get_their_noted_width_back_and_the_notes_go() {
        let stub = StubUmbriel::new();
        let state = TempDir::new().expect("temp dir");
        write_note(&state, "w1", "{\n  \"extent\": 0.59375\n}\n");
        write_note(&state, "w2", "{\"extent\": 1}\n");
        write_note(&state, "w4", "{\"maximized\": true}\n");
        write_note(&state, "w5", "{\"maximized\": true}\n");
        write_note(&state, "other", "{\"extent\": 0.1}\n");
        let windows = [
            json!({"id": "w1", "maximized": false}),
            json!({"id": "w2", "maximized": false}),
            json!({"id": "w3", "maximized": false}),
            json!({"id": "w4", "maximized": false}),
            json!({"id": "w5", "maximized": true}),
        ];

        restore_terminals(&stub.client(), state.path(), &windows).expect("terminals are restored");

        assert_eq!(
            stub.calls(),
            [
                "msg window-focus w1",
                "msg window-set-primary-extent 0.59375",
                "msg window-focus w2",
                "msg window-set-primary-extent 1",
                "msg window-focus w4",
                "msg window-toggle-maximize",
                "msg window-focus w5",
            ]
        );
        let left: Vec<_> = fs::read_dir(state.path().join("layouts"))
            .expect("layouts are listed")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["other.json"]);
    }

    #[test]
    fn a_failing_umbriel_keeps_the_note() {
        let stub = StubUmbriel::new().failing("msg");
        let state = TempDir::new().expect("temp dir");
        write_note(&state, "w1", "{\"extent\": 0.5}\n");

        let result = restore_terminals(
            &stub.client(),
            state.path(),
            &[json!({"id": "w1", "maximized": false})],
        );

        assert!(matches!(result, Err(LayoutError::Umbriel(_))));
        assert!(layout_file(state.path(), "w1").exists());
    }
}
