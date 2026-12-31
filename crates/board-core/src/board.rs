//! The board of one session, its items and the deliveries of what the user handed back.
//!
//! Board files are open-ended JSON: a session or the page may store fields this code knows
//! nothing about, which every read-modify-write keeps, in their order. A struct with `#[serde(flatten)]` for the unknown fields
//! cannot do that, since it writes its known fields first and the rest after them, which moves
//! keys. So the board, its session, its items and their parts are newtype views over an
//! order-preserving JSON object, with typed getters and setters for the fields that are known.
//! Do not turn them into structs.
//!
//! The views are generic over how they hold their object, so that the same getters serve a view
//! that borrows it, one that borrows it mutably and one that owns it. What a session writes is
//! not checked for its types, so a getter takes a field of the wrong type for an absent one, and
//! a flag is set by any value that [`is_filled`]. The one exception is what the user handed back
//! on an item that awaits them: a value there that is filled but no object leaves it unknown
//! whether the item was handed back, so everything that needs to know fails with
//! [`MalformedItem`].

use std::borrow::{Borrow, BorrowMut};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::deployments::REQUESTED;
use crate::pull_request::PullRequest;
use crate::typed_delivery::TypedState;
use crate::views;

/// An open-ended JSON object whose keys keep the order they were stored in.
pub type Fields = Map<String, Value>;

/// The number of every write and every hand-back of a board written before they were numbered,
/// which orders them before all numbered ones.
pub const UNNUMBERED: i64 = 0;

const FINISHED_AT: &str = "finishedAt";
const FINISHED_NOTE: &str = "finishedNote";
const INITIATIVE_DIR: &str = "initiativeDir";
/// Stored as the written views the session declared; a view of the session holds under the same
/// name those to draw.
const VIEWS: &str = "views";

/// Stored fields of a session that only the server uses, which no view shows.
const SESSION_PRIVATE: [&str; 1] = [INITIATIVE_DIR];

/// Fields a board file may hold that are not read: the title, the state and what the session is
/// doing are all derived.
const SESSION_UNREAD: [&str; 4] = ["title", "goal", "state", "now"];

/// Fields of an item the server derives, so a session may not write them.
pub const ITEM_DERIVED: [&str; 13] = [
    "id",
    "user",
    "createdAt",
    "updatedAt",
    "seq",
    "requestSeq",
    "pending",
    "typed",
    "automatic",
    "prState",
    "checks",
    "prStateRead",
    "deploy",
];

/// The fields of a delivery. An older board file holds others beside them, which are left behind
/// when the delivery is stored anew.
const DELIVERY_FIELDS: [&str; 4] = ["ref", "confirmed", "typed", "typedAt"];

/// Whether a stored value says anything: `null`, `false`, zero and anything empty do not.
#[must_use]
pub fn is_filled(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_none_or(|float| float != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

/// Typed reads of a field, where one of the wrong type reads as absent.
trait FieldAccess {
    fn str_field(&self, key: &str) -> Option<&str>;
    fn int_field(&self, key: &str) -> Option<i64>;
    fn is_set(&self, key: &str) -> bool;
}

impl FieldAccess for Fields {
    fn str_field(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }

    fn int_field(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(Value::as_i64)
    }

    fn is_set(&self, key: &str) -> bool {
        self.get(key).is_some_and(is_filled)
    }
}

/// Defines a view over an order-preserving JSON object, with the getters and setters that every
/// view has.
macro_rules! object_view {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize)]
        #[serde(transparent)]
        pub struct $name<F = Fields>(F);

        impl<F> $name<F> {
            #[must_use]
            pub const fn new(fields: F) -> Self {
                Self(fields)
            }

            #[must_use]
            pub fn into_fields(self) -> F {
                self.0
            }
        }

        impl<F: Borrow<Fields>> $name<F> {
            #[must_use]
            pub fn fields(&self) -> &Fields {
                self.0.borrow()
            }

            #[must_use]
            pub fn get(&self, key: &str) -> Option<&Value> {
                self.fields().get(key)
            }
        }

        impl<F: BorrowMut<Fields>> $name<F> {
            fn fields_mut(&mut self) -> &mut Fields {
                self.0.borrow_mut()
            }

            /// Sets a field, which keeps its place if it exists and goes last otherwise.
            pub fn set(&mut self, key: &str, value: impl Into<Value>) {
                self.fields_mut().insert(key.to_owned(), value.into());
            }

            /// Removes a field, which leaves the others in their order.
            pub fn remove(&mut self, key: &str) {
                self.fields_mut().shift_remove(key);
            }
        }
    };
}

object_view! {
    /// The fields of a session apart from its items.
    Session
}

object_view! {
    /// One item on a board.
    Item
}

object_view! {
    /// What the user handed back on an item.
    User
}

object_view! {
    /// How far an input got on its way to its session.
    Delivery
}

impl<F: Borrow<Fields>> Session<F> {
    #[must_use]
    pub fn updated_at(&self) -> Option<&str> {
        self.fields().str_field("updatedAt")
    }

    /// Whether the session is a deploy hub, which takes the deploy requests of pull requests: it
    /// declared the `deployments` view.
    #[must_use]
    pub fn accepts_deploy_requests(&self) -> bool {
        self.lists_view(views::DEPLOYMENTS.name)
    }

    /// The names in the session's stored list of declared views. A view that a field of its own
    /// declares need not be there: see [`views::declared`].
    pub fn listed_views(&self) -> impl Iterator<Item = &str> {
        self.get(VIEWS)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    #[must_use]
    pub fn lists_view(&self, name: &str) -> bool {
        self.listed_views().any(|listed| listed == name)
    }

    /// Whether the session names an initiative directory.
    #[must_use]
    pub fn names_initiative(&self) -> bool {
        self.fields().str_field(INITIATIVE_DIR).is_some()
    }

    #[must_use]
    pub fn is_archived(&self) -> bool {
        self.fields().is_set("archived")
    }

    /// When the session said that its work is complete, in the millisecond form, while it has had
    /// no new turn since.
    #[must_use]
    pub fn finished_at(&self) -> Option<&str> {
        self.fields().str_field(FINISHED_AT)
    }
}

impl<F: BorrowMut<Fields>> Session<F> {
    pub fn set_updated_at(&mut self, at: &str) {
        self.set("updatedAt", at);
    }

    /// Stores that the session's work was complete at `at`. The note of an earlier time goes.
    pub fn set_finished(&mut self, at: &str, note: Option<&str>) {
        self.set(FINISHED_AT, at);
        match note {
            Some(note) => self.set(FINISHED_NOTE, note),
            None => self.remove(FINISHED_NOTE),
        }
    }

    pub fn clear_finished(&mut self) {
        self.remove(FINISHED_AT);
        self.remove(FINISHED_NOTE);
    }
}

/// The title the board shows for a session: the custom title, which the user set, else the
/// automatic one. Empty and blank text counts as no title.
#[must_use]
pub fn displayed_title<'a>(custom: Option<&'a str>, automatic: Option<&'a str>) -> Option<&'a str> {
    [custom, automatic]
        .into_iter()
        .flatten()
        .find(|text| !text.trim().is_empty())
}

impl<F: Borrow<Fields>> User<F> {
    /// Whether it answers a decision or a report or, for an item of any other kind, marks it done.
    #[must_use]
    pub fn completes(&self, kind: Option<&str>) -> bool {
        let field = if matches!(kind, Some("decision" | "report")) {
            "answer"
        } else {
            "done"
        };
        self.fields().is_set(field)
    }

    /// Whether an agent the user gave the task to handed it back for them.
    #[must_use]
    pub fn is_by_agent(&self) -> bool {
        self.fields().str_field("by") == Some("agent")
    }

    /// When the user handed the input back, as the board stores it.
    #[must_use]
    pub fn at(&self) -> Option<&str> {
        self.fields().str_field("at")
    }

    #[must_use]
    pub fn seq(&self) -> Option<i64> {
        self.fields().int_field("seq")
    }
}

impl<F: Borrow<Fields>> Item<F> {
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.fields().str_field("title")
    }

    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.fields().str_field("status")
    }

    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        self.fields().str_field("kind")
    }

    #[must_use]
    pub fn url(&self) -> Option<&str> {
        self.fields().str_field("url")
    }

    /// The id of the initiative's phase the item belongs to.
    #[must_use]
    pub fn phase(&self) -> Option<&str> {
        self.fields().str_field("phase")
    }

    /// The id of the task of its phase the item stands for.
    #[must_use]
    pub fn task(&self) -> Option<&str> {
        self.fields().str_field("task")
    }

    /// The pull request a `pr` item is of: that of its `url`, or without a valid one that of its
    /// `repo` and `number`.
    #[must_use]
    pub fn pull_request(&self) -> Option<PullRequest> {
        if self.kind() != Some("pr") {
            return None;
        }
        self.url().and_then(PullRequest::from_url).or_else(|| {
            let repo = self.fields().str_field("repo")?;
            let number = self.fields().get("number")?.as_u64()?;
            PullRequest::from_url(&format!("https://github.com/{repo}/pull/{number}"))
                // A `repo` with a path of its own would be read as another pull request.
                .filter(|address| address.full_name() == repo && address.number() == number)
        })
    }

    /// Whether the item is an automatic PR item, one the server made from a session event.
    #[must_use]
    pub fn is_automatic(&self) -> bool {
        self.fields().is_set("automatic")
    }

    #[must_use]
    pub fn deploy_state(&self) -> Option<&str> {
        self.fields().str_field("deployState")
    }

    #[must_use]
    pub fn request_seq(&self) -> Option<i64> {
        self.fields().int_field("requestSeq")
    }

    /// The number of the item's last write, [`UNNUMBERED`] for one written before there were
    /// numbers.
    #[must_use]
    pub fn seq(&self) -> i64 {
        self.fields().int_field("seq").unwrap_or(UNNUMBERED)
    }

    /// When the item was first written, `None` for one written before boards kept the time.
    #[must_use]
    pub fn created_at(&self) -> Option<&str> {
        self.fields().str_field("createdAt")
    }

    #[must_use]
    pub fn updated_at(&self) -> Option<&str> {
        self.fields().str_field("updatedAt")
    }

    /// What the user handed back, if the item holds an object for it.
    #[must_use]
    pub fn user(&self) -> Option<User<&Fields>> {
        self.get("user").and_then(Value::as_object).map(User::new)
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        !matches!(self.status(), Some("done" | "dropped"))
    }

    /// Whether it is a report the user has not read. It is something to read and may be answered,
    /// but its session does not wait for that.
    #[must_use]
    pub fn is_unread_report(&self) -> bool {
        self.is_open() && self.kind() == Some("report")
    }

    #[must_use]
    pub fn awaits_user(&self) -> bool {
        self.is_open() && matches!(self.kind(), Some("action" | "decision"))
    }

    /// Whether the user answered a decision or a report or marked an action done, on the item of
    /// that id.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedItem`] when the item holds a `user` that is set but no object.
    pub fn handed_back(&self, item_id: &str) -> Result<bool, MalformedItem> {
        match self.get("user") {
            Some(Value::Object(user)) => Ok(User::new(user).completes(self.kind())),
            Some(user) if is_filled(user) => Err(MalformedItem(item_id.to_owned())),
            _ => Ok(false),
        }
    }

    /// The input the item of that id holds for its session, if any.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedItem`] when the item awaits the user or is an unread report, and holds a
    /// `user` that is set but no object.
    pub fn held_input(&self, item_id: &str) -> Result<Option<Input>, MalformedItem> {
        if self.awaits_user() && self.handed_back(item_id)? {
            return Ok(Some(self.hand_back_input(item_id)));
        }
        if self.is_unread_report() && self.handed_back(item_id)? {
            return Ok(Some(self.hand_back_input(item_id)));
        }
        Ok(None)
    }

    /// Whether this is a deployment that was kept on a board. The deploy queue holds them now, and
    /// is made from these rows once.
    #[must_use]
    pub fn is_former_deployment(&self) -> bool {
        self.kind() == Some("deploy")
    }

    /// The deploy request that a former deployment, the item of that id, still holds.
    pub(crate) fn former_request(&self, item_id: &str) -> Option<Input> {
        let is_requested =
            self.is_former_deployment() && self.is_open() && self.deploy_state() == Some(REQUESTED);
        is_requested.then(|| Input {
            item: item_id.to_owned(),
            kind: InputKind::Request,
            reference: self.request_seq(),
        })
    }

    fn hand_back_input(&self, item_id: &str) -> Input {
        Input {
            item: item_id.to_owned(),
            kind: InputKind::HandBack,
            reference: self.user().and_then(|user| user.seq()),
        }
    }
}

impl<F: BorrowMut<Fields>> Item<F> {
    pub fn set_status(&mut self, status: &str) {
        self.set("status", status);
    }

    pub fn set_seq(&mut self, seq: i64) {
        self.set("seq", seq);
    }

    pub fn set_created_at(&mut self, at: &str) {
        self.set("createdAt", at);
    }

    pub fn set_updated_at(&mut self, at: &str) {
        self.set("updatedAt", at);
    }
}

/// What kind of input an item holds for its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputKind {
    /// A deploy the user requested, on a former deployment.
    Request,
    /// An answer, a reply to a report or a done mark the user handed back.
    HandBack,
}

impl InputKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::HandBack => "hand_back",
        }
    }
}

/// Something the user handed back or requested, which an item holds for its session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Input {
    pub item: String,
    pub kind: InputKind,
    /// Tells this input from earlier input on the same item: the number the board's sequence
    /// gave it. A request that a session wrote to its own board, where the server sets requests,
    /// has none.
    pub reference: Option<i64>,
}

impl Input {
    /// What the board files the input's delivery under.
    #[must_use]
    pub fn key(&self) -> String {
        match self.kind {
            InputKind::Request => format!("{}#request", self.item),
            InputKind::HandBack => self.item.clone(),
        }
    }
}

/// What a delivery keeps of the message its input was typed into the session as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedRecord {
    Sent,
    Failed,
}

impl TypedRecord {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Failed => "failed",
        }
    }
}

impl Delivery {
    /// The delivery of an input that was never typed.
    #[must_use]
    pub fn fresh(input: &Input) -> Self {
        let mut fields = Fields::new();
        fields.insert(
            "ref".to_owned(),
            input.reference.map_or(Value::Null, Value::from),
        );
        fields.insert("confirmed".to_owned(), false.into());
        Self::new(fields)
    }
}

impl<F: Borrow<Fields>> Delivery<F> {
    /// Whether the delivery is of this input and not of earlier input on the same item.
    #[must_use]
    pub fn is_for(&self, input: &Input) -> bool {
        let reference = input.reference.map_or(Value::Null, Value::from);
        self.get("ref").unwrap_or(&Value::Null) == &reference
    }

    #[must_use]
    pub fn confirmed(&self) -> bool {
        self.fields().is_set("confirmed")
    }

    /// What became of the message the input was typed as, if it was typed.
    #[must_use]
    pub fn typed(&self) -> Option<TypedRecord> {
        let stored = self.fields().str_field("typed")?;
        [TypedRecord::Sent, TypedRecord::Failed]
            .into_iter()
            .find(|known| known.as_str() == stored)
    }

    /// When the input was typed last, in epoch seconds; 0 if it never was.
    #[must_use]
    pub fn typed_at(&self) -> f64 {
        self.get("typedAt").and_then(Value::as_f64).unwrap_or(0.0)
    }
}

/// What ties a board's session to a controllable session: the session host that runs the
/// session's program and listens on a control socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The controllable session's name, which its control socket `<name>.sock` carries.
    pub name: String,
    /// The process id of the program the session host runs.
    pub program_pid: u32,
    /// The session location, `host` or `cage`.
    pub location: String,
    /// The working directory the controllable session reported.
    pub cwd: String,
    /// Whether its session host types a delivery for the server.
    pub takes_deliveries: bool,
}

impl Link {
    fn from_fields(fields: &Fields) -> Option<Self> {
        Some(Self {
            name: fields.str_field("name")?.to_owned(),
            program_pid: fields
                .get("programPid")
                .and_then(Value::as_u64)
                .and_then(|pid| u32::try_from(pid).ok())?,
            location: fields.str_field("location")?.to_owned(),
            cwd: fields.str_field("cwd")?.to_owned(),
            takes_deliveries: fields.get("takesDeliveries") == Some(&Value::Bool(true)),
        })
    }

    fn into_value(self) -> Value {
        let mut fields = Fields::new();
        fields.insert("name".to_owned(), self.name.into());
        fields.insert("programPid".to_owned(), self.program_pid.into());
        fields.insert("location".to_owned(), self.location.into());
        fields.insert("cwd".to_owned(), self.cwd.into());
        if self.takes_deliveries {
            fields.insert("takesDeliveries".to_owned(), true.into());
        }
        Value::Object(fields)
    }
}

/// An item id that is not on the board.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no item {0} on this board")]
pub struct NoSuchItem(pub String);

/// An item that awaits the user and holds a `user` that is set but no object, so whether the user
/// handed it back cannot be told.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("item {0} holds a `user` that is no object")]
pub struct MalformedItem(pub String);

/// A JSON document that is not the board of a session.
#[derive(Debug, thiserror::Error)]
#[error("it holds no board of a session")]
pub struct NotABoard;

/// The board of one session: its fields, its items and the deliveries of what the user handed
/// back, apart from any field this code does not know.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Board(Fields);

impl Board {
    /// Takes a parsed board file.
    ///
    /// # Errors
    ///
    /// Returns [`NotABoard`] unless the value is an object whose `session` and `items` are
    /// objects, and whose items are objects.
    pub fn from_value(value: Value) -> Result<Self, NotABoard> {
        let Value::Object(fields) = value else {
            return Err(NotABoard);
        };
        let session_is_object = fields.get("session").is_some_and(Value::is_object);
        let items_are_objects = fields
            .get("items")
            .and_then(Value::as_object)
            .is_some_and(|items| items.values().all(Value::is_object));
        if session_is_object && items_are_objects {
            Ok(Self(fields))
        } else {
            Err(NotABoard)
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// The number of the board's last write, [`UNNUMBERED`] for one written before there were
    /// numbers.
    #[must_use]
    pub fn seq(&self) -> i64 {
        self.get("seq")
            .and_then(Value::as_i64)
            .unwrap_or(UNNUMBERED)
    }

    pub fn set_seq(&mut self, seq: i64) {
        self.0.insert("seq".to_owned(), seq.into());
    }

    /// Writes a member of the board that its own module reads and writes, or removes it, which
    /// leaves the others in their order.
    pub(crate) fn set_member(&mut self, key: &str, value: Option<Value>) {
        match value {
            Some(value) => {
                self.0.insert(key.to_owned(), value);
            }
            None => {
                self.0.shift_remove(key);
            }
        }
    }

    /// The controllable session the board's session belongs to. A `link` that is no object or
    /// lacks a field of its type counts as none.
    #[must_use]
    pub fn link(&self) -> Option<Link> {
        self.get("link")
            .and_then(Value::as_object)
            .and_then(Link::from_fields)
    }

    /// Links the board's session to a controllable session, in the place of the link it held.
    pub fn set_link(&mut self, link: &Link) {
        self.0.insert("link".to_owned(), link.clone().into_value());
    }

    /// Removes the link, valid or not, and says whether the board held one.
    pub fn remove_link(&mut self) -> bool {
        self.0.shift_remove("link").is_some()
    }

    /// The initiative directory the session names. It was checked when it was named, but nothing
    /// says that the board file still holds what was stored then, so whoever reads it checks it.
    #[must_use]
    pub fn initiative_dir(&self) -> Option<&str> {
        self.session().into_fields().get(INITIATIVE_DIR)?.as_str()
    }

    /// Whether the session has named an initiative directory or taken one back, and so is not to
    /// be given that of another session.
    #[must_use]
    pub fn has_decided_on_initiative(&self) -> bool {
        self.session().fields().contains_key(INITIATIVE_DIR)
    }

    /// Stores the initiative directory the session names. `None` takes it back, which is stored
    /// too: see [`has_decided_on_initiative`](Self::has_decided_on_initiative).
    pub fn set_initiative_dir(&mut self, directory: Option<&str>) {
        self.session_mut().set(INITIATIVE_DIR, directory);
    }

    /// Whether the session has declared a written view or taken one back, and so is not to be
    /// given the declarations of another session.
    #[must_use]
    pub fn has_decided_on_views(&self) -> bool {
        self.session().fields().contains_key(VIEWS)
    }

    /// Stores that the session declares the written view of that name.
    pub fn declare_view(&mut self, name: &str) {
        self.store_views(name, true);
    }

    /// Stores that the session does not declare the written view of that name. The list is kept
    /// when it is empty: see [`has_decided_on_views`](Self::has_decided_on_views).
    pub fn take_back_view(&mut self, name: &str) {
        self.store_views(name, false);
    }

    fn store_views(&mut self, name: &str, declared: bool) {
        let mut session = self.session_mut();
        let listed: Vec<Value> = session
            .listed_views()
            .filter(|listed| *listed != name)
            .chain(declared.then_some(name))
            .map(Value::from)
            .collect();
        session.set(VIEWS, listed);
    }

    #[must_use]
    pub fn session(&self) -> Session<&Fields> {
        Session::new(self.object("session"))
    }

    pub fn session_mut(&mut self) -> Session<&mut Fields> {
        Session::new(object_mut(&mut self.0, "session"))
    }

    /// The items in the order they were stored in.
    pub fn items(&self) -> impl Iterator<Item = (&str, Item<&Fields>)> {
        self.object("items")
            .iter()
            .map(|(id, item)| (id.as_str(), Item::new(as_object(item))))
    }

    #[must_use]
    pub fn item(&self, item_id: &str) -> Option<Item<&Fields>> {
        self.object("items")
            .get(item_id)
            .map(|item| Item::new(as_object(item)))
    }

    pub fn item_mut(&mut self, item_id: &str) -> Option<Item<&mut Fields>> {
        object_mut(&mut self.0, "items")
            .get_mut(item_id)
            .map(|item| Item::new(as_object_mut(item)))
    }

    /// Adds an item the board does not have yet, first written at `at`.
    pub fn add_item(&mut self, item_id: &str, mut item: Item, at: &str) {
        item.set_created_at(at);
        object_mut(&mut self.0, "items")
            .insert(item_id.to_owned(), Value::Object(item.into_fields()));
    }

    /// Removes an item, which leaves the others in their order. Returns the one removed.
    pub fn remove_item(&mut self, item_id: &str) -> Option<Item> {
        object_mut(&mut self.0, "items")
            .shift_remove(item_id)
            .map(|removed| Item::new(into_object(removed)))
    }

    /// The delivery the board keeps under the key, if it keeps one.
    #[must_use]
    pub fn stored_delivery(&self, key: &str) -> Option<Delivery<&Fields>> {
        self.get("deliveries")
            .and_then(Value::as_object)
            .and_then(|deliveries| deliveries.get(key))
            .and_then(Value::as_object)
            .filter(|delivery| !delivery.is_empty())
            .map(Delivery::new)
    }

    /// Keeps the delivery under the key, in the place of the one kept there before.
    pub fn set_delivery(&mut self, key: &str, delivery: Delivery) {
        let deliveries = self
            .0
            .entry("deliveries")
            .or_insert_with(|| Value::Object(Fields::new()));
        if !deliveries.is_object() {
            *deliveries = Value::Object(Fields::new());
        }
        if let Value::Object(deliveries) = deliveries {
            deliveries.insert(key.to_owned(), Value::Object(delivery.into_fields()));
        }
    }

    /// Whether the board holds nothing beyond what a registration report creates and what the
    /// server derives from session events. Anything not recognised counts as content.
    #[must_use]
    pub fn is_bare(&self) -> bool {
        self.0.iter().all(|(key, value)| match key.as_str() {
            "version" | "seq" | "link" => true,
            "session" => value.as_object().is_some_and(|session| {
                session.iter().all(|(field, value)| match field.as_str() {
                    "archived" => *value == Value::Bool(false),
                    "derivedState" => true,
                    _ => false,
                })
            }),
            "items" | "deliveries" => value.as_object().is_some_and(Map::is_empty),
            _ => false,
        })
    }

    /// How far the input got: the delivery the board keeps for it, or a fresh one when the board
    /// keeps none or keeps one of earlier input on the same item.
    #[must_use]
    pub fn delivery(&self, input: &Input) -> Delivery {
        self.stored_delivery(&input.key())
            .filter(|stored| stored.is_for(input))
            .map_or_else(
                || Delivery::fresh(input),
                |stored| {
                    let mut known = stored.fields().clone();
                    known.retain(|field, _| DELIVERY_FIELDS.contains(&field.as_str()));
                    Delivery::new(known)
                },
            )
    }

    /// The inputs the session has not confirmed, each with its delivery.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedItem`] for the first item whose input cannot be told.
    pub fn pending_inputs(&self) -> Result<Vec<(Input, Delivery)>, MalformedItem> {
        let mut pending = Vec::new();
        for (item_id, item) in self.items() {
            let Some(input) = item.held_input(item_id)? else {
                continue;
            };
            let delivery = self.delivery(&input);
            if !delivery.confirmed() {
                pending.push((input, delivery));
            }
        }
        Ok(pending)
    }

    /// The item as the API shows it: its stored fields, its id, `pending` while the session has
    /// not confirmed the input it holds, and how far the typed delivery of the input got. `None`
    /// if there is no such item.
    ///
    /// `now` is in epoch seconds.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedItem`] when the input the item holds cannot be told.
    pub fn item_view(&self, item_id: &str, now: f64) -> Result<Option<Fields>, MalformedItem> {
        self.item(item_id)
            .map(|item| self.render_item(item_id, &item, now))
            .transpose()
    }

    /// The session as the API shows it: its stored fields without those only the server uses and
    /// those no longer read, then what is derived from the board, then its items without the former
    /// deployments. `live` says whether the session's Claude Code runs right now, and `now` is in
    /// epoch seconds.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedItem`] for the first item whose input cannot be told.
    pub fn view(&self, sid: &str, live: bool, now: f64) -> Result<Fields, MalformedItem> {
        let mut items = Vec::new();
        let mut needs_you = 0_usize;
        for (item_id, item) in self.items() {
            if item.is_former_deployment() {
                continue;
            }
            items.push(self.render_item(item_id, &item, now)?);
            if item.awaits_user() && !item.handed_back(item_id)? {
                needs_you += 1;
            }
        }
        let mut view = without(self.session().fields(), &SESSION_PRIVATE);
        view.retain(|key, _| !SESSION_UNREAD.contains(&key.as_str()));
        view.insert("id".to_owned(), sid.into());
        view.insert("needsYou".to_owned(), needs_you.into());
        view.insert("live".to_owned(), live.into());
        let link = self.link();
        view.insert("controllable".to_owned(), link.is_some().into());
        if let Some(link) = link {
            view.insert("name".to_owned(), link.name.into());
            view.insert("location".to_owned(), link.location.into());
            view.insert("cwd".to_owned(), link.cwd.into());
        }
        view.insert(
            "items".to_owned(),
            Value::Array(items.into_iter().map(Value::Object).collect()),
        );
        Ok(view)
    }

    fn render_item(
        &self,
        item_id: &str,
        item: &Item<&Fields>,
        now: f64,
    ) -> Result<Fields, MalformedItem> {
        let mut view = item.fields().clone();
        view.insert("id".to_owned(), item_id.into());
        let held = item.held_input(item_id)?;
        if let Some(input) = &held
            && !self.delivery(input).confirmed()
        {
            view.insert("pending".to_owned(), true.into());
        }
        // An item that holds no input any more, such as a closed one, still tells of a delivery
        // that arrived.
        let typed = self
            .typed_state(item_id, item, now)
            .filter(|state| held.is_some() || *state == TypedState::Delivered);
        if let Some(state) = typed {
            view.insert("typed".to_owned(), state.as_str().into());
        }
        Ok(view)
    }

    /// How far the typed delivery of what the user handed back last on the item got, if that was
    /// typed.
    fn typed_state(&self, item_id: &str, item: &Item<&Fields>, now: f64) -> Option<TypedState> {
        item.user()?;
        self.delivery(&item.hand_back_input(item_id))
            .typed_state(now)
    }

    // `from_value` and `add_item` keep these two members objects, so they are always found.
    fn object(&self, key: &str) -> &Fields {
        self.0
            .get(key)
            .and_then(Value::as_object)
            .unwrap_or_else(|| unreachable!("a board always holds a `{key}` object"))
    }
}

/// A copy of the fields without those named.
#[must_use]
pub fn without(fields: &Fields, names: &[&str]) -> Fields {
    fields
        .iter()
        .filter(|(key, _)| !names.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn object_mut<'a>(fields: &'a mut Fields, key: &str) -> &'a mut Fields {
    fields
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| unreachable!("a board always holds a `{key}` object"))
}

fn as_object(value: &Value) -> &Fields {
    value
        .as_object()
        .unwrap_or_else(|| unreachable!("an item is always an object"))
}

fn as_object_mut(value: &mut Value) -> &mut Fields {
    value
        .as_object_mut()
        .unwrap_or_else(|| unreachable!("an item is always an object"))
}

fn into_object(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields,
        _ => unreachable!("an item is always an object"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nothing_zero_and_the_empty_are_not_filled() {
        for value in [
            json!(null),
            json!(false),
            json!(0),
            json!(0.0),
            json!(-0.0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert!(!is_filled(&value), "{value}");
        }
        for value in [
            json!(true),
            json!(1),
            json!(-1),
            json!(0.5),
            json!(u64::MAX),
            json!(" "),
            json!("0"),
            json!("false"),
            json!([null]),
            json!({"": null}),
        ] {
            assert!(is_filled(&value), "{value}");
        }
    }

    #[test]
    fn the_custom_title_wins_over_the_automatic_title() {
        assert_eq!(
            displayed_title(Some("custom"), Some("automatic")),
            Some("custom")
        );
    }

    #[test]
    fn the_automatic_title_shows_alone() {
        assert_eq!(displayed_title(None, Some("automatic")), Some("automatic"));
    }

    #[test]
    fn no_title_gives_none() {
        assert_eq!(displayed_title(None, None), None);
    }

    #[test]
    fn empty_and_blank_text_counts_as_no_title_at_every_position() {
        for blank in ["", "  ", "\t\n"] {
            assert_eq!(
                displayed_title(Some(blank), Some("automatic")),
                Some("automatic")
            );
            assert_eq!(displayed_title(None, Some(blank)), None);
            assert_eq!(displayed_title(Some(blank), Some(blank)), None);
        }
    }

    #[test]
    fn the_displayed_title_is_returned_as_given() {
        assert_eq!(
            displayed_title(Some("  spaced out "), None),
            Some("  spaced out ")
        );
    }

    fn board(value: Value) -> Board {
        Board::from_value(value).expect("test input is a board")
    }

    fn keys(fields: &Fields) -> Vec<&str> {
        fields.keys().map(String::as_str).collect()
    }

    fn object(value: Value) -> Fields {
        let Value::Object(fields) = value else {
            panic!("test input is an object");
        };
        fields
    }

    #[test]
    fn only_a_session_with_items_is_a_board() {
        for invalid in [
            json!([]),
            json!(null),
            json!({"items": {}}),
            json!({"session": {}}),
            json!({"session": [], "items": {}}),
            json!({"session": {}, "items": []}),
            json!({"session": {}, "items": {"a": []}}),
            json!({"session": {}, "items": {"a": {}, "b": null}}),
        ] {
            assert!(Board::from_value(invalid.clone()).is_err(), "{invalid}");
        }
        assert!(Board::from_value(json!({"session": {}, "items": {}})).is_ok());
    }

    #[test]
    fn a_user_that_is_not_set_is_no_hand_back() {
        for user in [json!(null), json!(""), json!(false), json!(0), json!([])] {
            let item = Item::new(object(
                json!({"kind": "action", "status": "open", "user": user}),
            ));
            assert!(item.user().is_none(), "{user}");
            assert_eq!(item.handed_back("a"), Ok(false), "{user}");
            assert_eq!(item.held_input("a"), Ok(None), "{user}");
        }
    }

    #[test]
    fn a_user_that_is_set_but_no_object_leaves_the_hand_back_unknown() {
        let malformed = MalformedItem("a".into());
        for user in [json!("done"), json!(1), json!(true), json!(["done"])] {
            let item = Item::new(object(
                json!({"kind": "action", "status": "open", "user": user}),
            ));
            assert_eq!(item.handed_back("a"), Err(malformed.clone()), "{user}");
            assert_eq!(item.held_input("a"), Err(malformed.clone()), "{user}");
        }
    }

    #[test]
    fn a_user_that_is_no_object_on_an_item_that_awaits_nobody_holds_no_input() {
        for item in [
            json!({"kind": "note", "status": "open", "user": "done"}),
            json!({"kind": "action", "status": "done", "user": "done"}),
        ] {
            assert_eq!(
                Item::new(object(item.clone())).held_input("a"),
                Ok(None),
                "{item}"
            );
        }
    }

    #[test]
    fn a_board_with_an_unknown_hand_back_can_neither_be_viewed_nor_delivered() {
        let board = board(json!({
            "session": {},
            "items": {
                "fine": {"kind": "decision", "status": "open", "user": {"answer": "A", "seq": 1}},
                "odd": {"kind": "action", "status": "open", "user": "not an object"},
            },
        }));
        let malformed = MalformedItem("odd".into());
        assert_eq!(board.view("s", false, 0.0), Err(malformed.clone()));
        assert_eq!(board.item_view("odd", 0.0), Err(malformed.clone()));
        assert!(
            board
                .item_view("fine", 0.0)
                .is_ok_and(|view| view.is_some())
        );
        assert_eq!(board.pending_inputs().err(), Some(malformed));
    }

    #[test]
    fn fields_of_the_wrong_type_count_as_absent() {
        let item = Item::new(object(
            json!({"status": 5, "kind": ["action"], "seq": "3", "requestSeq": 1.5}),
        ));
        assert_eq!(item.status(), None);
        assert!(item.is_open());
        assert!(!item.awaits_user());
        assert_eq!(item.seq(), UNNUMBERED);
        assert_eq!(item.request_seq(), None);
    }

    #[test]
    fn open_items_are_all_but_done_and_dropped() {
        let is_open = |status: Value| Item::new(object(json!({"status": status}))).is_open();
        assert!(is_open(json!("open")));
        assert!(is_open(json!("blocked")));
        assert!(!is_open(json!("done")));
        assert!(!is_open(json!("dropped")));
        assert!(Item::new(Fields::new()).is_open());
    }

    #[test]
    fn a_decision_is_handed_back_by_its_answer_and_an_action_by_done() {
        let handed_back = |item: Value| {
            Item::new(object(item))
                .handed_back("i")
                .expect("the user is an object or not set")
        };
        assert!(handed_back(
            json!({"kind": "decision", "user": {"answer": "A"}})
        ));
        assert!(!handed_back(
            json!({"kind": "decision", "user": {"answer": ""}})
        ));
        assert!(!handed_back(
            json!({"kind": "decision", "user": {"done": true}})
        ));
        assert!(handed_back(
            json!({"kind": "action", "user": {"done": true}})
        ));
        assert!(!handed_back(
            json!({"kind": "action", "user": {"done": false}})
        ));
        assert!(!handed_back(
            json!({"kind": "action", "user": {"answer": "A"}})
        ));
        assert!(!handed_back(json!({"kind": "action"})));
        assert!(handed_back(json!({"user": {"done": 1}})));
    }

    #[test]
    fn a_report_is_handed_back_by_a_reply() {
        let held = |item: Value| {
            Item::new(object(item))
                .held_input("i")
                .expect("the user is an object or not set")
        };
        assert_eq!(
            held(json!({"kind": "report", "status": "open", "user": {"answer": "A", "seq": 4}})),
            Some(Input {
                item: "i".into(),
                kind: InputKind::HandBack,
                reference: Some(4),
            })
        );
        for nothing in [
            json!({"kind": "report", "status": "open"}),
            json!({"kind": "report", "status": "open", "user": {"answer": null, "seq": 4}}),
            json!({"kind": "report", "status": "open", "user": {"done": true, "seq": 4}}),
            json!({"kind": "report", "status": "done", "user": {"answer": "A", "seq": 4}}),
        ] {
            assert_eq!(held(nothing.clone()), None, "{nothing}");
        }
    }

    #[test]
    fn a_report_never_awaits_the_user() {
        let board = board(json!({
            "session": {},
            "items": {
                "unread": {"kind": "report", "status": "open", "title": "R", "body": "B"},
                "replied": {
                    "kind": "report", "status": "open", "title": "R", "body": "B",
                    "user": {"answer": "A", "seq": 4},
                },
                "read": {"kind": "report", "status": "done", "title": "R", "body": "B"},
            },
        }));
        for id in ["unread", "replied", "read"] {
            assert!(!board.item(id).expect("item").awaits_user(), "{id}");
        }
        let view = board.view("s", false, 0.0).expect("well-formed items");
        assert_eq!(view["needsYou"], 0);
    }

    #[test]
    fn a_former_deployment_holds_a_request_until_it_is_taken_up() {
        let former = |fields: Value| {
            let item = Item::new(object(fields));
            assert_eq!(item.held_input("i"), Ok(None), "it is no input any more");
            item.former_request("i")
        };
        let request = |reference| {
            Some(Input {
                item: "i".into(),
                kind: InputKind::Request,
                reference,
            })
        };
        assert_eq!(
            former(json!({"kind": "deploy", "deployState": "requested", "requestSeq": 9})),
            request(Some(9))
        );
        assert_eq!(
            former(json!({"kind": "deploy", "deployState": "requested"})),
            request(None)
        );
        assert_eq!(
            former(json!({"kind": "deploy", "deployState": "requested", "status": "done"})),
            None
        );
        assert_eq!(
            former(json!({"kind": "deploy", "deployState": "merged"})),
            None
        );
    }

    #[test]
    fn an_open_item_holds_what_the_user_handed_back() {
        let held = |item: Value| {
            Item::new(object(item))
                .held_input("i")
                .expect("the user is an object or not set")
        };
        assert_eq!(
            held(json!({"kind": "decision", "user": {"answer": "A", "seq": 4}})),
            Some(Input {
                item: "i".into(),
                kind: InputKind::HandBack,
                reference: Some(4),
            })
        );
        assert_eq!(
            held(json!({"kind": "decision", "status": "done", "user": {"answer": "A"}})),
            None
        );
        assert_eq!(held(json!({"kind": "note", "user": {"answer": "A"}})), None);
    }

    #[test]
    fn a_request_is_filed_under_its_own_key() {
        let request = Input {
            item: "i".into(),
            kind: InputKind::Request,
            reference: None,
        };
        let hand_back = Input {
            kind: InputKind::HandBack,
            ..request.clone()
        };
        assert_eq!(request.key(), "i#request");
        assert_eq!(hand_back.key(), "i");
        assert_eq!(InputKind::Request.as_str(), "request");
        assert_eq!(InputKind::HandBack.as_str(), "hand_back");
    }

    #[test]
    fn a_delivery_of_earlier_input_starts_from_nothing() {
        let board = board(json!({
            "session": {},
            "items": {},
            "deliveries": {
                "a": {"ref": 5, "confirmed": true, "typed": "sent", "typedAt": 1000.0},
                "b": {},
            },
        }));
        let input = |item: &str, reference| Input {
            item: item.into(),
            kind: InputKind::HandBack,
            reference,
        };
        assert_eq!(
            board.delivery(&input("a", Some(5))).fields(),
            board.stored_delivery("a").expect("stored").fields()
        );
        for fresh in [
            input("a", Some(6)),
            input("a", None),
            input("b", None),
            input("c", Some(1)),
        ] {
            let delivery = board.delivery(&fresh);
            assert_eq!(delivery, Delivery::fresh(&fresh));
            assert!(!delivery.confirmed());
        }
        assert_eq!(
            keys(Delivery::fresh(&input("a", Some(6))).fields()),
            ["ref", "confirmed"]
        );
    }

    #[test]
    fn a_delivery_leaves_the_fields_of_an_older_board_behind() {
        let board = board(json!({
            "session": {},
            "items": {},
            "deliveries": {"a": {
                "ref": 5, "count": 2, "watcher": "w", "confirmed": false,
                "at": 1000.0, "outcome": "reported", "typed": "failed", "typedAt": 1100.0,
            }},
        }));
        let input = Input {
            item: "a".into(),
            kind: InputKind::HandBack,
            reference: Some(5),
        };
        assert_eq!(
            Value::Object(board.delivery(&input).into_fields()),
            json!({"ref": 5, "confirmed": false, "typed": "failed", "typedAt": 1100.0})
        );
    }

    /// Items of every state a view derives something from, at `now` = 2000.
    fn viewed_board() -> Board {
        board(json!({
            "version": 1,
            "seq": 12,
            "session": {
                "title": "S", "goal": "G", "state": "done", "now": "N",
                "updatedAt": "2026-12-15T10:00:00Z", "note": "n",
            },
            "items": {
                "answered": {
                    "kind": "decision", "status": "open", "title": "q1",
                    "user": {"answer": "A", "seq": 5},
                },
                "todo": {"kind": "action", "status": "open", "title": "t1"},
                "request": {
                    "kind": "deploy", "status": "open", "deployState": "requested", "requestSeq": 9,
                },
                "stale": {
                    "kind": "decision", "status": "open",
                    "user": {"answer": "B", "seq": 6},
                },
                "closed": {"kind": "action", "status": "done"},
                "confirmed": {
                    "kind": "action", "status": "open",
                    "user": {"done": true, "seq": 2},
                },
            },
            "deliveries": {
                "answered": {"ref": 5, "confirmed": false},
                "request#request": {"ref": 9, "confirmed": false},
                "stale": {"ref": 4, "confirmed": true},
                "confirmed": {"ref": 2, "confirmed": true},
            },
        }))
    }

    #[test]
    fn an_item_view_shows_how_far_its_pending_input_got() {
        let board = viewed_board();
        let view = |id: &str| {
            board
                .item_view(id, 2000.0)
                .expect("a well-formed item")
                .expect("item")
        };

        assert_eq!(
            Value::Object(view("answered")),
            json!({
                "kind": "decision", "status": "open", "title": "q1",
                "user": {"answer": "A", "seq": 5},
                "id": "answered", "pending": true,
            })
        );
        assert_eq!(
            keys(&view("answered")),
            ["kind", "status", "title", "user", "id", "pending"]
        );
        assert_eq!(
            Value::Object(view("stale")),
            json!({
                "kind": "decision", "status": "open", "user": {"answer": "B", "seq": 6},
                "id": "stale", "pending": true,
            })
        );
        for plain in ["todo", "closed", "confirmed"] {
            let view = view(plain);
            assert!(view.get("pending").is_none(), "{plain}");
            assert_eq!(view.get("id"), Some(&json!(plain)));
        }
        assert!(
            board
                .item_view("missing", 2000.0)
                .is_ok_and(|view| view.is_none())
        );
    }

    #[test]
    fn a_stored_id_keeps_its_place_in_the_item_view() {
        let board = board(json!({
            "session": {},
            "items": {"a": {"id": "old", "kind": "action", "status": "open"}},
        }));
        let view = board
            .item_view("a", 0.0)
            .expect("a well-formed item")
            .expect("item");
        assert_eq!(
            Value::Object(view),
            json!({"id": "a", "kind": "action", "status": "open"})
        );
    }

    #[test]
    fn a_session_view_adds_what_is_derived() {
        let view = viewed_board()
            .view("sid", true, 2000.0)
            .expect("well-formed items");

        assert_eq!(
            keys(&view),
            [
                "updatedAt",
                "note",
                "id",
                "needsYou",
                "live",
                "controllable",
                "items",
            ]
        );
        assert_eq!(view["id"], "sid");
        assert_eq!(view["needsYou"], 1);
        assert_eq!(view["live"], true);
        assert_eq!(view["controllable"], false);
        let items = view["items"].as_array().expect("items are a list");
        let ids: Vec<_> = items
            .iter()
            .map(|item| item["id"].as_str().expect("id"))
            .collect();
        assert_eq!(
            ids,
            ["answered", "todo", "stale", "closed", "confirmed"],
            "the former deployment is left out"
        );
        assert_eq!(items[0]["pending"], true);
    }

    #[test]
    fn the_initiative_directory_is_stored_and_in_no_view() {
        let mut board = board(json!({"session": {"title": "S", "note": "n"}, "items": {}}));
        assert_eq!(board.initiative_dir(), None);
        assert!(!board.has_decided_on_initiative());

        for directory in [Some("/work/plan"), None] {
            board.set_initiative_dir(directory);
            assert_eq!(board.initiative_dir(), directory);
            assert!(board.has_decided_on_initiative());
            let view = board.view("s", false, 0.0).expect("well-formed items");
            assert_eq!(keys(&view)[..2], ["note", "id"]);
        }
    }

    #[test]
    fn a_declared_view_is_listed_once_beside_the_others() {
        let mut board = board(json!({"session": {"title": "S", "views": ["other"]}, "items": {}}));
        board.declare_view("deployments");
        board.declare_view("deployments");
        assert_eq!(
            Value::Object(board.session().fields().clone()),
            json!({"title": "S", "views": ["other", "deployments"]})
        );
        assert!(board.session().accepts_deploy_requests());
    }

    #[test]
    fn a_view_taken_back_is_undeclared_and_stays_a_decision() {
        for session in [json!({"views": ["deployments"]}), json!({})] {
            let mut board = board(json!({"session": session, "items": {}}));
            board.take_back_view("deployments");
            assert_eq!(
                Value::Object(board.session().fields().clone()),
                json!({"views": []}),
                "{session}"
            );
            assert!(!board.session().accepts_deploy_requests());
            assert!(board.has_decided_on_views());
            assert!(!board.is_bare());
        }
    }

    #[test]
    fn a_session_that_never_declared_a_view_has_not_decided_on_views() {
        let decided =
            |session: Value| board(json!({"session": session, "items": {}})).has_decided_on_views();
        assert!(!decided(
            json!({"title": "S", "initiativeDir": "/work/plan"})
        ));
        assert!(decided(json!({"views": ["deployments"]})));
        assert!(decided(json!({"views": []})));
    }

    #[test]
    fn an_initiative_directory_that_is_no_text_is_none() {
        let board = board(json!({"session": {"initiativeDir": ["/work/plan"]}, "items": {}}));
        assert_eq!(board.initiative_dir(), None);
    }

    #[test]
    fn without_drops_the_named_fields_and_keeps_the_order() {
        let fields = object(json!({"z": 1, "count": 2, "a": 3, "outcome": 4}));
        let kept = without(&fields, &["outcome", "count", "absent"]);
        assert_eq!(keys(&kept), ["z", "a"]);
        assert_eq!(keys(&fields), ["z", "count", "a", "outcome"]);
    }

    #[test]
    fn pending_inputs_are_those_the_session_has_not_confirmed() {
        let board = viewed_board();
        let pending: Vec<_> = board
            .pending_inputs()
            .expect("well-formed items")
            .into_iter()
            .map(|(input, _)| input.item)
            .collect();
        assert_eq!(pending, ["answered", "stale"]);
    }

    #[test]
    fn setting_a_known_field_keeps_its_place_among_unknown_ones() {
        let mut board = board(json!({
            "x": 1,
            "session": {"a": 1, "updatedAt": "old", "b": 2},
            "items": {"i": {"p": 1, "status": "open", "q": 2}},
            "y": 2,
        }));
        board.session_mut().set_updated_at("new");
        board.item_mut("i").expect("item").set_status("done");
        board.item_mut("i").expect("item").set_seq(8);
        assert_eq!(
            serde_json::to_string(&board).expect("serializes"),
            r#"{"x":1,"session":{"a":1,"updatedAt":"new","b":2},"items":{"i":{"p":1,"status":"done","q":2,"seq":8}},"y":2}"#
        );
    }

    #[test]
    fn an_added_item_comes_last_and_has_the_time_of_its_first_write() {
        let mut board = board(json!({"session": {}, "items": {"b": {"n": 1}, "a": {"n": 2}}}));
        board.add_item(
            "c",
            Item::new(object(json!({"n": 3}))),
            "2026-12-15T10:00:00Z",
        );
        let items: Vec<_> = board
            .items()
            .map(|(id, item)| (id, item.created_at().map(str::to_owned)))
            .collect();
        assert_eq!(
            items,
            [
                ("b", None),
                ("a", None),
                ("c", Some("2026-12-15T10:00:00Z".to_owned()))
            ]
        );
    }

    fn api_link() -> Link {
        Link {
            name: "api".into(),
            program_pid: 48211,
            location: "cage".into(),
            cwd: "/home/user/code/api".into(),
            takes_deliveries: false,
        }
    }

    #[test]
    fn a_board_a_report_creates_is_bare() {
        let mut created = board(json!({
            "version": 2,
            "seq": 7,
            "session": {"archived": false},
            "items": {},
            "deliveries": {},
        }));
        created.set_link(&api_link());
        assert!(created.is_bare());

        let mut without_deliveries = board(json!({
            "version": 2,
            "seq": 7,
            "session": {"archived": false},
            "items": {},
        }));
        without_deliveries.set_link(&api_link());
        assert!(without_deliveries.is_bare());

        assert!(board(json!({"session": {}, "items": {}})).is_bare());
    }

    #[test]
    fn a_derived_state_leaves_a_board_bare() {
        let derived = json!({
            "state": "your_turn",
            "reason": "finished",
            "since": "2025-12-15T07:00:00.000Z",
        });
        assert!(
            board(json!({
                "session": {"archived": false, "derivedState": derived},
                "items": {},
            }))
            .is_bare()
        );
        for content in [
            json!({"session": {"title": "t", "derivedState": derived}, "items": {}}),
            json!({"session": {"derivedState": derived}, "items": {"a": {}}}),
        ] {
            assert!(!board(content.clone()).is_bare(), "{content}");
        }
    }

    #[test]
    fn a_board_with_any_content_is_not_bare() {
        for content in [
            json!({"session": {"title": "t"}, "items": {}}),
            json!({"session": {"archived": true}, "items": {}}),
            json!({"session": {"archived": "false"}, "items": {}}),
            json!({"session": {"archived": null}, "items": {}}),
            json!({"session": {"archived": false, "note": 1}, "items": {}}),
            json!({"session": {}, "items": {"a": {}}}),
            json!({"session": {}, "items": {}, "deliveries": {"k": {"n": 1}}}),
            json!({"session": {}, "items": {}, "deliveries": []}),
            json!({"session": {}, "items": {}, "unknown": null}),
        ] {
            assert!(!board(content.clone()).is_bare(), "{content}");
        }
        let items_not_an_object = Board(object(json!({"session": {}, "items": []})));
        assert!(!items_not_an_object.is_bare());
    }

    #[test]
    fn a_link_round_trip_keeps_every_other_key_and_the_order_of_the_file() {
        let mut board = board(json!({
            "x": 1,
            "version": 2,
            "session": {"a": 1},
            "seq": 7,
            "items": {"i": {"p": 1}},
            "y": 2,
        }));
        let before = serde_json::to_string(&board).expect("serializes");

        board.set_link(&api_link());
        assert_eq!(board.link(), Some(api_link()));
        assert_eq!(
            keys(&board.0),
            ["x", "version", "session", "seq", "items", "y", "link"]
        );
        assert_eq!(
            serde_json::to_string(&board.get("link")).expect("serializes"),
            r#"{"name":"api","programPid":48211,"location":"cage","cwd":"/home/user/code/api"}"#
        );

        assert!(board.remove_link());
        assert_eq!(board.link(), None);
        assert_eq!(serde_json::to_string(&board).expect("serializes"), before);
    }

    #[test]
    fn setting_a_link_over_an_existing_one_keeps_its_place() {
        let mut board = board(json!({
            "link": {"name": "old", "programPid": 1, "location": "host", "cwd": "/old"},
            "session": {},
            "items": {},
            "deliveries": {},
        }));
        board.set_link(&api_link());
        assert_eq!(keys(&board.0), ["link", "session", "items", "deliveries"]);
        assert_eq!(board.link(), Some(api_link()));
    }

    #[test]
    fn removing_a_link_from_a_board_without_one_changes_nothing() {
        let mut board = board(json!({"seq": 1, "session": {}, "items": {}}));
        let before = board.clone();
        assert!(!board.remove_link());
        assert_eq!(board, before);
    }

    #[test]
    fn removing_a_malformed_link_says_there_was_one() {
        let mut board = board(json!({"session": {}, "items": {}, "link": "api"}));
        assert!(board.remove_link());
        assert!(board.get("link").is_none());
    }

    #[test]
    fn a_board_without_a_link_is_not_controllable() {
        let view = viewed_board()
            .view("sid", true, 2000.0)
            .expect("well-formed items");
        assert_eq!(view["controllable"], false);
        assert!(!view.contains_key("name"));
        assert!(!view.contains_key("location"));
        assert!(!view.contains_key("cwd"));
    }

    #[test]
    fn a_linked_board_shows_where_its_session_is_controllable() {
        let mut board = viewed_board();
        board.set_link(&api_link());
        let view = board.view("sid", true, 2000.0).expect("well-formed items");
        assert_eq!(
            keys(&view),
            [
                "updatedAt",
                "note",
                "id",
                "needsYou",
                "live",
                "controllable",
                "name",
                "location",
                "cwd",
                "items",
            ]
        );
        assert_eq!(view["controllable"], true);
        assert_eq!(view["name"], "api");
        assert_eq!(view["location"], "cage");
        assert_eq!(view["cwd"], "/home/user/code/api");
    }

    #[test]
    fn a_link_tells_whether_its_session_takes_deliveries() {
        let link = Link {
            takes_deliveries: true,
            ..api_link()
        };
        let mut board = viewed_board();
        board.set_link(&link);
        assert_eq!(board.link(), Some(link));
        assert_eq!(
            serde_json::to_string(&board.get("link")).expect("serializes"),
            r#"{"name":"api","programPid":48211,"location":"cage","cwd":"/home/user/code/api","takesDeliveries":true}"#
        );

        for other in [json!("true"), json!(1), json!(null), json!(false)] {
            let mut stored = board.clone();
            let link = stored.0.get_mut("link").expect("linked");
            link["takesDeliveries"] = other.clone();
            assert_eq!(stored.link(), Some(api_link()), "{other}");
        }
    }

    #[test]
    fn a_malformed_link_counts_as_no_link() {
        let valid = json!({"name": "api", "programPid": 48211, "location": "host", "cwd": "/w"});
        let with = |field: &str, value: Value| {
            let mut link = valid.clone();
            link[field] = value;
            link
        };
        let without_field = |field: &str| {
            let mut link = valid.clone();
            link.as_object_mut().expect("object").shift_remove(field);
            link
        };
        for malformed in [
            json!("api"),
            json!(null),
            json!([]),
            json!({}),
            without_field("name"),
            without_field("programPid"),
            without_field("location"),
            without_field("cwd"),
            with("name", json!(1)),
            with("programPid", json!(-1)),
            with("programPid", json!(4_294_967_296_u64)),
            with("programPid", json!(1.5)),
            with("programPid", json!("1")),
            with("location", json!(true)),
            with("cwd", json!(null)),
        ] {
            let board = board(json!({"session": {}, "items": {}, "link": malformed}));
            assert_eq!(board.link(), None, "{malformed}");
            let view = board.view("sid", true, 0.0).expect("well-formed items");
            assert_eq!(view["controllable"], false, "{malformed}");
            assert!(!view.contains_key("location"), "{malformed}");
        }
        let largest = with("programPid", json!(u32::MAX));
        let board = board(json!({"session": {}, "items": {}, "link": largest}));
        assert_eq!(board.link().map(|link| link.program_pid), Some(u32::MAX));
    }
}
