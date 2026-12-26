//! Pairing, using and revoking devices, against a private directory of their own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Instant;

use tempfile::TempDir;

use super::*;

const TERMINAL: &str = "/api/sessions/s/terminal";
const WALL_START: &str = "2030-01-02T12:00:00Z";

struct Fixture {
    parent: TempDir,
    seconds: Arc<AtomicU64>,
    shutdown: CancellationToken,
    start: Instant,
}

impl Fixture {
    fn new() -> Self {
        Self {
            parent: tempfile::tempdir().unwrap(),
            seconds: Arc::default(),
            shutdown: CancellationToken::new(),
            start: Instant::now(),
        }
    }

    fn directory(&self) -> PathBuf {
        self.parent.path().join("private")
    }

    fn list_file(&self) -> PathBuf {
        self.directory().join(list::FILE_NAME)
    }

    fn clock(&self) -> Clock {
        let start = self.start;
        let wall_start: Timestamp = WALL_START.parse().unwrap();
        let (monotonic, wall) = (Arc::clone(&self.seconds), Arc::clone(&self.seconds));
        let passed = |seconds: &AtomicU64| Duration::from_secs(seconds.load(Ordering::SeqCst));
        Clock {
            monotonic: Arc::new(move || start + passed(&monotonic)),
            wall: Arc::new(move || wall_start + passed(&wall)),
        }
    }

    fn pass(&self, time: Duration) {
        self.seconds.fetch_add(time.as_secs(), Ordering::SeqCst);
    }

    /// The devices as a server that starts now knows them.
    fn open(&self) -> Arc<PairedDevices> {
        Arc::new(PairedDevices::open(
            Some(&self.directory()),
            self.clock(),
            self.shutdown.clone(),
        ))
    }
}

fn pair(devices: &PairedDevices, name: &str) -> NewDevice {
    let code = devices.make_code(Some(name), Maker::Owner).unwrap();
    devices.redeem(&code.expose(), None).unwrap()
}

fn names(devices: &PairedDevices) -> Vec<String> {
    let listed = devices.list().unwrap();
    listed.into_iter().map(|device| device.name).collect()
}

fn failure<T>(result: Result<T, PairingError>) -> PairingError {
    result.err().expect("a refusal")
}

fn is_known(devices: &PairedDevices, device: &NewDevice) -> bool {
    devices.note_use(&device.token.digest()).is_ok()
}

#[test]
fn a_redeemed_code_gives_a_token_that_a_restart_keeps() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let waiting = devices.make_code(None, Maker::Owner).unwrap();

    let phone = pair(&devices, "Phone");

    assert_eq!(phone.name, "Phone");
    assert!(is_known(&devices, &phone));
    let restarted = fixture.open();
    assert!(is_known(&restarted, &phone));
    assert_eq!(names(&restarted), ["Phone"]);
    assert!(matches!(
        failure(restarted.redeem(&waiting.expose(), None)),
        PairingError::InvalidCode
    ));
}

#[test]
fn the_list_holds_the_digest_and_is_for_the_user_alone() {
    let fixture = Fixture::new();
    let phone = pair(&fixture.open(), "Phone");

    let content = fs::read_to_string(fixture.list_file()).unwrap();

    assert!(!content.contains(phone.token.expose()));
    assert!(content.contains(&String::from(phone.token.digest())));
    let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(fixture.list_file()), 0o600);
    assert_eq!(mode(fixture.directory()), 0o700);
}

#[test]
fn a_device_is_named_by_the_code_then_by_itself_then_plainly() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let redeem = |of_code: Option<&str>, own: Option<&str>| {
        let code = devices.make_code(of_code, Maker::Owner).unwrap();
        devices.redeem(&code.expose(), own).unwrap().name
    };

    assert_eq!(redeem(Some("Phone"), Some("Tablet")), "Phone");
    assert_eq!(redeem(None, Some("Tablet\u{7}")), "Tablet");
    assert_eq!(redeem(Some("\u{7}"), Some("Tablet")), "Tablet 2");
    assert_eq!(redeem(None, None), "device");
}

#[test]
fn a_code_is_redeemed_by_one_of_two_at_once() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    for _ in 0..20 {
        let code = devices.make_code(None, Maker::Owner).unwrap().expose();
        let both_ready = Barrier::new(2);
        let redeem = || {
            both_ready.wait();
            devices.redeem(&code, None).is_ok()
        };

        let (one, other) = thread::scope(|scope| {
            let one = scope.spawn(redeem);
            let other = scope.spawn(redeem);
            (one.join().unwrap(), other.join().unwrap())
        });

        assert_ne!(one, other);
    }
    assert_eq!(names(&devices).len(), 20);
}

#[test]
fn a_code_is_not_spent_on_a_device_that_could_not_be_saved() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let code = devices.make_code(None, Maker::Owner).unwrap().expose();
    fs::write(fixture.directory(), "a file in the way").unwrap();

    let refused = failure(devices.redeem(&code, None));

    assert!(matches!(refused, PairingError::List(_)));
    assert_eq!(names(&devices), [""; 0]);
    fs::remove_file(fixture.directory()).unwrap();
    assert!(devices.redeem(&code, None).is_ok());
}

#[test]
fn a_list_that_cannot_be_used_is_left_as_it_is() {
    for content in ["not a list", r#"{"version":2,"machines":[]}"#] {
        let fixture = Fixture::new();
        let phone = pair(&fixture.open(), "Phone");
        fs::write(fixture.list_file(), content).unwrap();

        let devices = fixture.open();

        assert!(!is_known(&devices, &phone));
        for refused in [
            failure(devices.make_code(None, Maker::Owner)),
            failure(devices.redeem("ABCD-EFGH", None)),
            failure(devices.list()),
            failure(devices.revoke("Phone")),
        ] {
            assert!(matches!(refused, PairingError::UnusableList), "{refused}");
            assert_eq!(refused.status(), Some(StatusCode::CONFLICT));
        }
        devices.write_last_uses();
        let kept = fs::read_to_string(fixture.list_file()).unwrap();
        assert_eq!(kept, content);
    }
}

#[test]
fn a_board_without_a_private_directory_says_which_setting_it_lacks() {
    let devices = PairedDevices::open(None, Clock::default(), CancellationToken::new());
    let token = DeviceToken::shown("abd_example").unwrap().digest();

    for refused in [
        failure(devices.make_code(None, Maker::Owner)),
        failure(devices.redeem("ABCD-EFGH", None)),
        failure(devices.list()),
        failure(devices.revoke("Phone")),
        failure(devices.make_ticket(&token, TERMINAL.to_owned())),
    ] {
        assert_eq!(refused.status(), Some(StatusCode::CONFLICT));
        assert!(refused.to_string().contains("AGENT_BOARD_PRIVATE_DIR"));
    }
}

#[test]
fn the_last_use_is_written_once_an_hour() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let phone = pair(&devices, "Phone").token.digest();

    assert!(devices.note_use(&phone).unwrap());
    fixture.pass(Duration::from_mins(59));
    assert!(!devices.note_use(&phone).unwrap());
    fixture.pass(Duration::from_mins(1));
    assert!(devices.note_use(&phone).unwrap());
    devices.write_last_uses();

    let listed = fixture.open().list().unwrap();
    let last_use = listed.first().and_then(|device| device.last_use);
    assert_eq!(last_use, Some("2030-01-02T13:00:00Z".parse().unwrap()));
}

#[tokio::test]
async fn a_last_use_that_cannot_be_written_fails_nothing() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let phone = pair(&devices, "Phone").token.digest();
    fs::remove_dir_all(fixture.directory()).unwrap();
    fs::write(fixture.directory(), "a file in the way").unwrap();

    assert!(devices.check_token(&phone).is_ok());
    devices.write_last_uses();

    assert!(devices.check_token(&phone).is_ok());
}

#[test]
fn revoking_ends_the_token_the_codes_and_the_tickets_of_one_device() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let (phone, tablet) = (pair(&devices, "Phone"), pair(&devices, "Tablet"));
    let made_by = |device: &NewDevice| {
        let token = device.token.digest();
        let code = devices.make_code(None, Maker::Device(token)).unwrap();
        let ticket = devices.make_ticket(&token, TERMINAL.to_owned()).unwrap();
        (code.expose(), ticket)
    };
    let (code_of_phone, ticket_of_phone) = made_by(&phone);
    let (code_of_tablet, ticket_of_tablet) = made_by(&tablet);

    assert_eq!(devices.revoke("Phone").unwrap(), "Phone");

    assert!(!is_known(&devices, &phone));
    assert!(is_known(&devices, &tablet));
    let opens = |ticket: &TerminalTicket| {
        let opened = devices.spend_ticket(ticket.expose(), TERMINAL, None);
        opened.is_ok()
    };
    assert!(!opens(&ticket_of_phone));
    assert!(opens(&ticket_of_tablet));
    assert!(devices.redeem(&code_of_phone, None).is_err());
    assert!(devices.redeem(&code_of_tablet, None).is_ok());
    let token = phone.token.digest();
    for refused in [
        failure(devices.make_code(None, Maker::Device(token))),
        failure(devices.make_ticket(&token, TERMINAL.to_owned())),
    ] {
        assert!(matches!(refused, PairingError::NotPaired));
    }
    assert!(matches!(
        failure(devices.revoke("Phone")),
        PairingError::NoSuchDevice
    ));
    assert!(!is_known(&fixture.open(), &phone));
}

#[test]
fn revoking_and_stopping_close_the_terminals_opened_with_a_ticket() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let opened_by = |device: &NewDevice| {
        let ticket = devices
            .make_ticket(&device.token.digest(), TERMINAL.to_owned())
            .unwrap();
        devices
            .spend_ticket(ticket.expose(), TERMINAL, None)
            .unwrap()
    };
    let of_phone = opened_by(&pair(&devices, "Phone"));
    let of_tablet = opened_by(&pair(&devices, "Tablet"));

    devices.revoke("Phone").unwrap();
    assert!(of_phone.is_cancelled());
    assert!(!of_tablet.is_cancelled());

    fixture.shutdown.cancel();
    assert!(of_tablet.is_cancelled());
}

#[test]
fn a_race_between_revoking_and_opening_leaves_no_terminal_open() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    for _ in 0..20 {
        let phone = pair(&devices, "Phone");
        let ticket = devices
            .make_ticket(&phone.token.digest(), TERMINAL.to_owned())
            .unwrap();
        let both_ready = Barrier::new(2);

        let opened = thread::scope(|scope| {
            let opening = scope.spawn(|| {
                both_ready.wait();
                devices.spend_ticket(ticket.expose(), TERMINAL, None)
            });
            both_ready.wait();
            devices.revoke("Phone").unwrap();
            opening.join().unwrap()
        });

        assert!(opened.is_err() || opened.is_ok_and(|closing| closing.is_cancelled()));
    }
}

#[test]
fn a_ticket_shown_by_another_device_opens_nothing() {
    let fixture = Fixture::new();
    let devices = fixture.open();
    let phone = pair(&devices, "Phone").token.digest();
    let tablet = pair(&devices, "Tablet").token.digest();
    let opens = |shown: &SecretDigest| {
        let ticket = devices.make_ticket(&phone, TERMINAL.to_owned()).unwrap();
        let opened = devices.spend_ticket(ticket.expose(), TERMINAL, Some(shown));
        opened.is_ok()
    };

    assert!(opens(&phone));
    assert!(!opens(&tablet));
}
