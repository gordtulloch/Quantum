//! The management API (SRS MGMT): JSON over HTTP, on the loopback interface only, every request
//! but the health check carrying the token from the server's information file.
//!
//! ```text
//! GET    /api/v1/health                  no token
//! GET    /api/v1/status
//! GET    /api/v1/drivers                 available drivers
//! GET    /api/v1/drivers/running         state, process and devices of each
//! POST   /api/v1/drivers/{name}          start
//! DELETE /api/v1/drivers/{name}          stop
//! POST   /api/v1/drivers/{name}/restart
//! GET    /api/v1/log?after=<number>      lines since that number
//! POST   /api/v1/shutdown
//! ```

use crate::manager::{Manager, Refusal};
use crate::router::Input;
use crate::{catalogue, log};
use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::net::TcpListener;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Notify, oneshot};

pub struct Api {
    pub manager: Arc<Manager>,
    pub router: UnboundedSender<Input>,
    pub token: String,
    pub indi_port: u16,
    pub api_port: u16,
    pub started: Instant,
    pub shutdown: Arc<Notify>,
}

type Shared = State<Arc<Api>>;

fn error(status: StatusCode, message: impl ToString) -> Response {
    (status, Json(json!({ "error": message.to_string() }))).into_response()
}

fn outcome(result: Result<(), Refusal>) -> Response {
    match result {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e @ Refusal::Unknown(_)) => error(StatusCode::NOT_FOUND, e),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

/// Compare without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

async fn authorise(State(api): Shared, request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match given {
        Some(token) if same(token.as_bytes(), api.token.as_bytes()) => next.run(request).await,
        _ => error(StatusCode::UNAUTHORIZED, "a valid token is required"),
    }
}

async fn status(State(api): Shared) -> Json<Value> {
    Json(json!({
        "server": "Quantum",
        "version": env!("CARGO_PKG_VERSION"),
        "pid": std::process::id(),
        "indi_port": api.indi_port,
        "api_port": api.api_port,
        "uptime_s": api.started.elapsed().as_secs(),
    }))
}

async fn available(State(api): Shared) -> Json<Value> {
    let running: Vec<String> = api.manager.list().await.into_iter().map(|(n, _)| n).collect();
    let mut drivers = catalogue::installed();
    for d in &mut drivers {
        d["running"] = json!(running.iter().any(|n| d["name"] == n.as_str()));
    }
    Json(json!(drivers))
}

async fn running(State(api): Shared) -> Json<Value> {
    let (reply, answer) = oneshot::channel();
    let _ = api.router.send(Input::Devices { reply });
    let devices: HashMap<String, Vec<String>> = answer.await.unwrap_or_default();
    let drivers: Vec<Value> = api
        .manager
        .list()
        .await
        .into_iter()
        .map(|(name, s)| {
            json!({
                "name": name,
                "label": catalogue::label(&name),
                "state": s.state,
                "pid": s.pid,
                "restarts": s.restarts,
                "devices": devices.get(&name).cloned().unwrap_or_default(),
            })
        })
        .collect();
    Json(json!(drivers))
}

async fn start(State(api): Shared, Path(name): Path<String>) -> Response {
    outcome(api.manager.start(&name).await)
}

async fn stop(State(api): Shared, Path(name): Path<String>) -> Response {
    outcome(api.manager.stop(&name).await)
}

async fn restart(State(api): Shared, Path(name): Path<String>) -> Response {
    match api.manager.stop(&name).await {
        Ok(()) => outcome(api.manager.start(&name).await),
        refused => outcome(refused),
    }
}

async fn read_log(Query(query): Query<HashMap<String, String>>) -> Json<Value> {
    let after = query.get("after").and_then(|v| v.parse().ok()).unwrap_or(0);
    let (next, lines) = log::since(after);
    let lines: Vec<Value> = lines.into_iter().map(|(n, text)| json!({ "seq": n, "text": text })).collect();
    Json(json!({ "next": next, "lines": lines }))
}

async fn shutdown(State(api): Shared) -> Json<Value> {
    log::log("shutdown requested through the API");
    api.shutdown.notify_one();
    Json(json!({ "ok": true }))
}

pub async fn serve(listener: TcpListener, api: Arc<Api>) -> std::io::Result<()> {
    let guarded = Router::new()
        .route("/status", get(status))
        .route("/drivers", get(available))
        .route("/drivers/running", get(running))
        .route("/drivers/{name}", post(start).delete(stop))
        .route("/drivers/{name}/restart", post(restart))
        .route("/log", get(read_log))
        .route("/shutdown", post(shutdown))
        .route_layer(middleware::from_fn_with_state(api.clone(), authorise));
    let app = Router::new()
        .route("/api/v1/health", get(|| async { Json(json!({ "ok": true, "server": "Quantum" })) }))
        .nest("/api/v1", guarded)
        .with_state(api);
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn tokens_must_match_whole() {
        assert!(super::same(b"abc", b"abc"));
        assert!(!super::same(b"abc", b"abd") && !super::same(b"abc", b"ab") && !super::same(b"", b"a"));
    }
}
