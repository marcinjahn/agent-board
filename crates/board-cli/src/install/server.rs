//! Stopping the board server that runs from the old location.

use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;

use super::{Action, InstallContext, InstallError};

const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTH_BODY_LIMIT: u64 = 1024;

/// Asks the board server on the configured port to stop, if one answers. The next `sb` call
/// starts a server from the new location.
///
/// # Errors
///
/// Fails when a board server answers but refuses or does not complete the shutdown request.
pub fn stop(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let port = ctx.port;
    let base = format!("http://127.0.0.1:{port}");
    let agent = Agent::new_with_defaults();

    if !is_board_server(&agent, &base) {
        return Ok(vec![Action::NoServer { port }]);
    }
    agent
        .post(format!("{base}/api/shutdown"))
        .config()
        .timeout_global(Some(SHUTDOWN_TIMEOUT))
        .build()
        .content_type("application/json")
        .send("{}")
        .map_err(|source| InstallError::Shutdown { port, source })?;
    Ok(vec![Action::ServerStopped { port }])
}

/// Whether the port answers the board's health check. Anything else there, or nothing, is not
/// a board server.
fn is_board_server(agent: &Agent, base: &str) -> bool {
    let Ok(mut response) = agent
        .get(format!("{base}/health"))
        .config()
        .timeout_global(Some(HEALTH_TIMEOUT))
        .build()
        .call()
    else {
        return false;
    };
    response
        .body_mut()
        .with_config()
        .limit(HEALTH_BODY_LIMIT)
        .read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<Value>(&body).ok())
        .is_some_and(|health| health == json!({"service": "session-board"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::test_support::{Fixture, StubServer, unused_port};

    #[test]
    fn a_board_server_is_asked_to_stop() {
        let stub = StubServer::start(r#"{"service": "session-board"}"#, 2);
        let fixture = Fixture::bare(stub.port);

        let actions = stop(&fixture.ctx).unwrap();

        assert_eq!(actions, [Action::ServerStopped { port: stub.port }]);
        assert_eq!(
            actions[0].to_string(),
            format!(
                "stopped the board server on port {}; the next sb call starts the new one",
                stub.port
            )
        );
        let host = format!("127.0.0.1:{}", stub.port);
        let requests = stub.finish();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            (requests[0].method.as_str(), requests[0].path.as_str()),
            ("GET", "/health")
        );
        assert_eq!(requests[0].header("host"), Some(host.as_str()));
        assert_eq!(
            (requests[1].method.as_str(), requests[1].path.as_str()),
            ("POST", "/api/shutdown")
        );
        assert_eq!(requests[1].header("host"), Some(host.as_str()));
        assert_eq!(requests[1].header("content-type"), Some("application/json"));
        assert_eq!(requests[1].body, "{}");
    }

    #[test]
    fn another_service_on_the_port_is_left_alone() {
        for health in [r#"{"service": "other"}"#, "not json", "{}"] {
            let stub = StubServer::start(health, 1);
            let fixture = Fixture::bare(stub.port);

            let actions = stop(&fixture.ctx).unwrap();

            assert_eq!(actions, [Action::NoServer { port: stub.port }]);
            assert_eq!(stub.finish().len(), 1, "only the health check is sent");
        }
    }

    #[test]
    fn nothing_listening_means_nothing_to_stop() {
        let port = unused_port();
        let fixture = Fixture::bare(port);

        let actions = stop(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!("no board server answers on port {port}; nothing to stop")
        );
    }
}
