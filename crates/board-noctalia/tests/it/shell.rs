//! A stand-in for the desktop shell: it runs the plugin's entries, each in a Luau machine of its own,
//! starts no program, and records what the entries ask for. It refuses what the real shell would only
//! log: an undeclared setting, a missing translation, an unknown control or an unknown prop of one.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a helper that fails fails its test"
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use board_noctalia::FILES;
use mlua::{Error, Function, Lua, MultiValue, Table, Value};
use serde_json::{Map, Value as Json, json};

const COMMON_PROPS: &[&str] = &["key", "width", "height", "flexGrow", "opacity", "visible"];
const CONTAINER_PROPS: &[&str] = &[
    "gap",
    "padding",
    "paddingH",
    "paddingV",
    "align",
    "justify",
    "fill",
    "radius",
    "border",
    "borderWidth",
    "minWidth",
    "minHeight",
    "onClick",
    "onHover",
    "tooltip",
];
const CONTROLS: &[(&str, &[&str])] = &[
    ("column", CONTAINER_PROPS),
    ("row", CONTAINER_PROPS),
    (
        "scroll",
        &[
            "gap",
            "padding",
            "paddingH",
            "paddingV",
            "align",
            "justify",
            "fill",
            "radius",
            "border",
            "borderWidth",
        ],
    ),
    (
        "label",
        &[
            "text",
            "fontSize",
            "color",
            "fontWeight",
            "fontFamily",
            "maxWidth",
            "maxLines",
            "textAlign",
        ],
    ),
    ("glyph", &["name", "size", "color"]),
    (
        "image",
        &[
            "path",
            "radius",
            "fit",
            "border",
            "borderWidth",
            "onClick",
            "onHover",
            "tooltip",
        ],
    ),
    (
        "button",
        &[
            "text",
            "glyph",
            "fontSize",
            "glyphSize",
            "variant",
            "contentAlign",
            "controlSize",
            "tooltip",
            "enabled",
            "selected",
            "onClick",
            "onRightClick",
            "onHover",
        ],
    ),
];

#[derive(Clone)]
pub struct Node {
    pub kind: String,
    pub props: Map<String, Json>,
    on_click: Option<Function>,
    pub children: Vec<Node>,
}

impl Node {
    fn from_table(table: &Table) -> mlua::Result<Self> {
        let kind: String = table.get("kind")?;
        let mut props = Map::new();
        let mut on_click = None;
        for pair in table.get::<Table>("props")?.pairs::<String, Value>() {
            match pair? {
                (name, Value::Function(function)) => {
                    assert_eq!(name, "onClick", "only a press is expected to be handled");
                    on_click = Some(function);
                }
                (name, value) => {
                    props.insert(name, to_json(&value)?);
                }
            }
        }
        let children = table
            .get::<Vec<Table>>("children")?
            .iter()
            .map(Node::from_table)
            .collect::<mlua::Result<_>>()?;
        Ok(Self {
            kind,
            props,
            on_click,
            children,
        })
    }

    /// This node and every one below it, from the top.
    pub fn all(&self) -> Vec<&Node> {
        let mut nodes = vec![self];
        nodes.extend(self.children.iter().flat_map(Node::all));
        nodes
    }

    /// Every drawn text, from the top.
    pub fn texts(&self) -> Vec<&str> {
        self.all()
            .into_iter()
            .filter_map(|node| node.props.get("text")?.as_str())
            .collect()
    }

    pub fn shows(&self, text: &str) -> bool {
        self.texts().contains(&text)
    }

    pub fn only(&self, kind: &str) -> &Node {
        let found: Vec<_> = self
            .all()
            .into_iter()
            .filter(|node| node.kind == kind)
            .collect();
        assert_eq!(found.len(), 1, "one {kind} is expected");
        found[0]
    }

    pub fn is_pressable(&self) -> bool {
        self.on_click.is_some()
    }

    /// The row of the session with this title.
    pub fn session(&self, title: &str) -> &Node {
        self.all()
            .into_iter()
            .rfind(|node| {
                let key = node.props.get("key").and_then(Json::as_str);
                key.is_some_and(|key| key.starts_with("session-")) && node.shows(title)
            })
            .expect("the session has a row")
    }

    /// The fill of the count this node shows.
    pub fn count_fill(&self) -> Option<&str> {
        self.all()
            .into_iter()
            .find(|node| node.props.get("key") == Some(&json!("count")))
            .and_then(|node| node.props["fill"].as_str())
    }

    pub fn press(&self, text: &str) {
        let pressed = self
            .all()
            .into_iter()
            .rfind(|node| node.is_pressable() && node.shows(text))
            .expect("something with this text can be pressed");
        pressed.on_click.clone().unwrap().call::<()>(()).unwrap();
    }
}

#[derive(Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
struct Recorded {
    config: BTreeMap<String, Json>,
    words: BTreeMap<String, String>,
    installed: Option<String>,
    programs: Vec<String>,
    refuses_to_start: bool,
    vertical: bool,
    runs: Vec<Vec<String>>,
    waiting_for_a_result: Vec<(Lua, Function)>,
    state: BTreeMap<String, Json>,
    watchers: Vec<(Lua, String, Function)>,
    toggled: Vec<String>,
    interval: Option<f64>,
    visible: bool,
    tooltip: String,
    bar: Option<Node>,
    panel: Option<Node>,
    panel_closed: bool,
}

pub struct Shell {
    recorded: Rc<RefCell<Recorded>>,
}

pub struct Entry {
    lua: Lua,
}

impl Entry {
    pub fn call(&self, callback: &str) {
        let callback: Function = self.lua.globals().get(callback).unwrap();
        callback.call::<()>(()).unwrap();
    }
}

pub fn plugin_file(path: &str) -> &'static str {
    let file = FILES
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("the plugin has no {path}"));
    std::str::from_utf8(file.content).unwrap()
}

fn to_json(value: &Value) -> mlua::Result<Json> {
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(value) => json!(value),
        Value::Integer(value) => json!(value),
        #[expect(
            clippy::cast_possible_truncation,
            reason = "whole numbers are kept whole"
        )]
        Value::Number(value) if value.fract() == 0.0 => json!(*value as i64),
        Value::Number(value) => json!(value),
        Value::String(value) => json!(value.to_str()?.to_owned()),
        Value::Table(table) if table.raw_len() > 0 => Json::Array(
            table
                .sequence_values::<Value>()
                .map(|value| to_json(&value?))
                .collect::<mlua::Result<_>>()?,
        ),
        Value::Table(table) => {
            let mut object = Map::new();
            for pair in table.pairs::<String, Value>() {
                let (key, value) = pair?;
                object.insert(key, to_json(&value)?);
            }
            Json::Object(object)
        }
        other => {
            return Err(Error::runtime(format!(
                "{} is not plain data",
                other.type_name()
            )));
        }
    })
}

fn to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(value) => Value::Boolean(*value),
        Json::Number(value) => Value::Number(value.as_f64().unwrap()),
        Json::String(value) => Value::String(lua.create_string(value)?),
        Json::Array(values) => {
            let table = lua.create_table()?;
            for value in values {
                table.raw_push(to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
        Json::Object(values) => {
            let table = lua.create_table()?;
            for (key, value) in values {
                table.raw_set(key.as_str(), to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

/// The settings of the manifest with their defaults.
fn default_settings() -> BTreeMap<String, Json> {
    let manifest: toml::Table = plugin_file("plugin.toml").parse().unwrap();
    let settings_of = |table: &toml::Table| {
        table
            .get("setting")
            .and_then(toml::Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut settings = settings_of(&manifest);
    for widget in manifest["widget"].as_array().unwrap() {
        settings.extend(settings_of(widget.as_table().unwrap()));
    }
    settings
        .iter()
        .map(|setting| {
            let key = setting["key"].as_str().unwrap().to_owned();
            (key, serde_json::to_value(&setting["default"]).unwrap())
        })
        .collect()
}

impl Shell {
    /// `agent-board` is on the `PATH`, no `installed.json` exists, and every setting has its default.
    pub fn new() -> Self {
        let recorded = Recorded {
            config: default_settings(),
            words: serde_json::from_str(plugin_file("translations/en.json")).unwrap(),
            programs: vec!["agent-board".to_owned()],
            visible: true,
            ..Recorded::default()
        };
        Self {
            recorded: Rc::new(RefCell::new(recorded)),
        }
    }

    pub fn set(&self, setting: &str, value: Json) {
        let previous = self
            .recorded
            .borrow_mut()
            .config
            .insert(setting.to_owned(), value);
        assert!(
            previous.is_some(),
            "{setting} is no setting of the manifest"
        );
    }

    pub fn install(&self, binary: &str, version: &str) {
        let installed = json!({ "binary": binary, "version": version, "files": ["plugin.toml"] });
        self.recorded.borrow_mut().installed = Some(installed.to_string());
    }

    pub fn has_programs(&self, programs: &[&str]) {
        self.recorded.borrow_mut().programs = programs.iter().map(ToString::to_string).collect();
    }

    pub fn refuses_to_start_programs(&self) {
        self.recorded.borrow_mut().refuses_to_start = true;
    }

    pub fn has_a_vertical_bar(&self) {
        self.recorded.borrow_mut().vertical = true;
    }

    /// Lets the oldest run that has not ended end with this result.
    pub fn ends_with(&self, exit_code: i32, stdout: &str, timed_out: bool) {
        self.end_run(0, exit_code, stdout, timed_out);
    }

    /// Lets the run started last end with this document; older ones stay without an end.
    pub fn latest_prints(&self, document: &Json) {
        let latest = self.recorded.borrow().waiting_for_a_result.len() - 1;
        self.end_run(latest, 0, &document.to_string(), false);
    }

    fn end_run(&self, index: usize, exit_code: i32, stdout: &str, timed_out: bool) {
        let (lua, callback) = self
            .recorded
            .borrow_mut()
            .waiting_for_a_result
            .remove(index);
        let result = lua.create_table().unwrap();
        result.set("exitCode", exit_code).unwrap();
        result.set("stdout", stdout).unwrap();
        result.set("stderr", "").unwrap();
        result.set("timedOut", timed_out).unwrap();
        callback.call::<()>(result).unwrap();
    }

    pub fn prints(&self, document: &Json) {
        self.ends_with(0, &document.to_string(), false);
    }

    /// Every program started so far, with its arguments.
    pub fn runs(&self) -> Vec<Vec<String>> {
        self.recorded.borrow().runs.clone()
    }

    pub fn last_run(&self) -> Vec<String> {
        self.runs().pop().expect("a program was started")
    }

    pub fn interval(&self) -> Option<f64> {
        self.recorded.borrow().interval
    }

    pub fn toggled(&self) -> Vec<String> {
        self.recorded.borrow().toggled.clone()
    }

    pub fn is_visible(&self) -> bool {
        self.recorded.borrow().visible
    }

    pub fn tooltip(&self) -> String {
        self.recorded.borrow().tooltip.clone()
    }

    pub fn bar(&self) -> Node {
        self.recorded
            .borrow()
            .bar
            .clone()
            .expect("the mark is drawn")
    }

    pub fn panel(&self) -> Node {
        self.recorded
            .borrow()
            .panel
            .clone()
            .expect("the panel is drawn")
    }

    pub fn panel_was_closed(&self) -> bool {
        self.recorded.borrow().panel_closed
    }

    pub fn start(&self, entry: &str) -> Entry {
        let lua = Lua::new();
        self.provide_noctalia(&lua).unwrap();
        self.provide_surfaces(&lua).unwrap();
        provide_controls(&lua).unwrap();
        provide_require(&lua).unwrap();
        lua.load(plugin_file(entry)).set_name(entry).exec().unwrap();
        Entry { lua }
    }

    fn function<A, R>(
        &self,
        lua: &Lua,
        answer: impl Fn(&Lua, &RefCell<Recorded>, A) -> mlua::Result<R> + 'static,
    ) -> mlua::Result<Function>
    where
        A: mlua::FromLuaMulti,
        R: mlua::IntoLuaMulti,
    {
        let recorded = Rc::clone(&self.recorded);
        lua.create_function(move |lua, arguments| answer(lua, &recorded, arguments))
    }

    fn provide_noctalia(&self, lua: &Lua) -> mlua::Result<()> {
        let noctalia = lua.create_table()?;
        noctalia.set(
            "getConfig",
            self.function(lua, |lua, recorded, key: String| {
                let value = recorded.borrow().config.get(&key).cloned();
                to_lua(
                    lua,
                    &value.ok_or_else(|| Error::runtime(format!("{key} is undeclared")))?,
                )
            })?,
        )?;
        noctalia.set(
            "setUpdateInterval",
            self.function(lua, |_, recorded, interval: f64| {
                recorded.borrow_mut().interval = Some(interval);
                Ok(())
            })?,
        )?;
        noctalia.set(
            "tr",
            self.function(
                lua,
                |_, recorded, (key, values): (String, Option<Table>)| {
                    let mut words = recorded
                        .borrow()
                        .words
                        .get(&key)
                        .cloned()
                        .ok_or_else(|| Error::runtime(format!("{key} has no translation")))?;
                    if let Some(values) = values {
                        for pair in values.pairs::<String, String>() {
                            let (name, value) = pair?;
                            words = words.replace(&format!("{{{name}}}"), &value);
                        }
                    }
                    Ok(words)
                },
            )?,
        )?;
        noctalia.set(
            "readFile",
            self.function(lua, |_, recorded, path: String| {
                assert_eq!(path, "installed.json", "no other file is read");
                Ok(recorded.borrow().installed.clone())
            })?,
        )?;
        let is_there = |_: &Lua, recorded: &RefCell<Recorded>, program: String| {
            Ok(recorded.borrow().programs.contains(&program))
        };
        noctalia.set("fileExists", self.function(lua, is_there)?)?;
        noctalia.set("commandExists", self.function(lua, is_there)?)?;
        noctalia.set(
            "expandPath",
            lua.create_function(|_, path: String| Ok(path.replacen('~', "/home/someone", 1)))?,
        )?;
        noctalia.set(
            "togglePanel",
            self.function(lua, |_, recorded, id: String| {
                recorded.borrow_mut().toggled.push(id);
                Ok(())
            })?,
        )?;
        // Takes a list of arguments only, never a line for a shell.
        noctalia.set(
            "runAsync",
            self.function(
                lua,
                |lua, recorded, (arguments, done): (Vec<String>, Option<Function>)| {
                    let mut recorded = recorded.borrow_mut();
                    recorded.runs.push(arguments);
                    if recorded.refuses_to_start {
                        return Ok(false);
                    }
                    if let Some(done) = done {
                        recorded.waiting_for_a_result.push((lua.clone(), done));
                    }
                    Ok(true)
                },
            )?,
        )?;

        provide_text_functions(lua, &noctalia)?;
        noctalia.set("state", self.shared_state(lua)?)?;
        lua.globals().set("noctalia", noctalia)
    }

    fn shared_state(&self, lua: &Lua) -> mlua::Result<Table> {
        let state = lua.create_table()?;
        state.set(
            "get",
            self.function(lua, |lua, recorded, key: String| {
                let value = recorded.borrow().state.get(&key).cloned();
                to_lua(lua, &value.unwrap_or_default())
            })?,
        )?;
        state.set(
            "set",
            self.function(lua, |_, recorded, (key, value): (String, Value)| {
                let value = to_json(&value)?;
                recorded
                    .borrow_mut()
                    .state
                    .insert(key.clone(), value.clone());
                let watchers = recorded.borrow().watchers.clone();
                for (lua, watched, watcher) in watchers {
                    if watched == key {
                        watcher.call::<()>(to_lua(&lua, &value)?)?;
                    }
                }
                Ok(())
            })?,
        )?;
        state.set(
            "watch",
            self.function(lua, |lua, recorded, (key, watcher): (String, Function)| {
                recorded
                    .borrow_mut()
                    .watchers
                    .push((lua.clone(), key, watcher));
                Ok(())
            })?,
        )?;
        Ok(state)
    }

    fn provide_surfaces(&self, lua: &Lua) -> mlua::Result<()> {
        let bar = lua.create_table()?;
        bar.set(
            "isVertical",
            self.function(lua, |_, recorded, ()| Ok(recorded.borrow().vertical))?,
        )?;
        bar.set(
            "setVisible",
            self.function(lua, |_, recorded, visible: bool| {
                recorded.borrow_mut().visible = visible;
                Ok(())
            })?,
        )?;
        bar.set(
            "setTooltip",
            self.function(lua, |_, recorded, tooltip: String| {
                recorded.borrow_mut().tooltip = tooltip;
                Ok(())
            })?,
        )?;
        bar.set(
            "render",
            self.function(lua, |_, recorded, tree: Table| {
                recorded.borrow_mut().bar = Some(Node::from_table(&tree)?);
                Ok(())
            })?,
        )?;
        lua.globals().set("barWidget", bar)?;

        let panel = lua.create_table()?;
        panel.set(
            "render",
            self.function(lua, |_, recorded, tree: Table| {
                recorded.borrow_mut().panel = Some(Node::from_table(&tree)?);
                Ok(())
            })?,
        )?;
        panel.set(
            "close",
            self.function(lua, |_, recorded, ()| {
                recorded.borrow_mut().panel_closed = true;
                Ok(())
            })?,
        )?;
        lua.globals().set("panel", panel)
    }
}

fn provide_text_functions(lua: &Lua, noctalia: &Table) -> mlua::Result<()> {
    let string = lua.create_table()?;
    string.set(
        "trim",
        lua.create_function(|_, text: String| Ok(text.trim().to_owned()))?,
    )?;
    noctalia.set("string", string)?;

    let decoder = lua.create_table()?;
    decoder.set(
        "decode",
        lua.create_function(|lua, text: String| match serde_json::from_str(&text) {
            Ok(value) => Ok((to_lua(lua, &value)?, None)),
            Err(error) => Ok((Value::Nil, Some(error.to_string()))),
        })?,
    )?;
    noctalia.set("json", decoder)
}

fn provide_require(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set(
        "require",
        lua.create_function(|lua, path: String| {
            let path = path
                .strip_prefix("./")
                .expect("a module's path is relative");
            assert_eq!(
                std::path::Path::new(path).extension(),
                Some("luau".as_ref())
            );
            lua.load(plugin_file(path)).set_name(path).eval::<Value>()
        })?,
    )
}

fn provide_controls(lua: &Lua) -> mlua::Result<()> {
    let ui = lua.create_table()?;
    for &(kind, own_props) in CONTROLS {
        ui.set(
            kind,
            lua.create_function(move |lua, arguments: MultiValue| {
                let (props, children) =
                    <(Table, Option<Table>) as mlua::FromLuaMulti>::from_lua_multi(arguments, lua)?;
                for pair in props.pairs::<String, Value>() {
                    let (name, _) = pair?;
                    if !COMMON_PROPS.contains(&&*name) && !own_props.contains(&&*name) {
                        return Err(Error::runtime(format!("ui.{kind} has no prop {name}")));
                    }
                }
                let node = lua.create_table()?;
                node.set("kind", kind)?;
                node.set("props", props)?;
                node.set("children", children.map_or_else(|| lua.create_table(), Ok)?)?;
                Ok(node)
            })?,
        )?;
    }
    lua.globals().set("ui", ui)
}

pub fn session(title: &str, count: u32) -> Json {
    json!({
        "id": title.to_lowercase().replace(' ', "-"),
        "title": title,
        "state": format!("State of {title}"),
        "count": count,
        "url": format!("http://board.example/#{}", title.to_lowercase().replace(' ', "-")),
    })
}

pub fn group(key: &str, title: &str, sessions: &[Json]) -> Json {
    json!({ "key": key, "title": title, "sessions": sessions })
}

/// What `agent-board waiting --json` prints for a board that answers.
pub fn answer(total: u32, groups: &[Json]) -> Json {
    json!({
        "state": "ok",
        "boardUrl": "http://board.example/",
        "widgetVersion": "1.0.0",
        "version": 1,
        "total": total,
        "groups": groups,
    })
}

pub fn trouble(state: &str) -> Json {
    let mut document = json!({
        "state": state,
        "boardUrl": "http://board.example/",
        "widgetVersion": "1.0.0",
    });
    if state == "unreachable" {
        document["reason"] = json!("nothing is listening");
    }
    document
}
