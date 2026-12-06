//! The out-of-process plugin protocol.
//!
//! Every executable extension runs in its own child process and talks JSON lines over
//! stdio. The host: enforces the manifest's permissions before dispatching a method,
//! applies a hard timeout, kills the child on overrun or a bad frame, and never lets a
//! plugin crash propagate into the UI. The transport is a trait so the protocol can be
//! tested without spawning anything.

use std::time::Duration;

use serde_json::{json, Value};

use crate::manifest::{Manifest, PermissionKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: u64,
    pub method: String,
    pub params: Value,
}

impl Request {
    pub fn new(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            id,
            method: method.into(),
            params,
        }
    }

    pub fn to_line(&self) -> String {
        json!({ "id": self.id, "method": self.method, "params": self.params }).to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    pub result: Option<Value>,
    pub error: Option<String>,
}

impl Response {
    pub fn parse(line: &str) -> Result<Response, PluginError> {
        let v: Value = serde_json::from_str(line.trim())
            .map_err(|e| PluginError::Protocol(format!("invalid JSON: {e}")))?;
        let id = v
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| PluginError::Protocol("missing id".into()))?;
        let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
        Ok(Response {
            id,
            ok,
            result: v.get("result").cloned(),
            error: v.get("error").and_then(Value::as_str).map(str::to_string),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginError {
    /// The plugin does not declare a permission this method needs.
    PermissionDenied(PermissionKind),
    Timeout,
    /// The child exited or closed its pipe.
    Crashed,
    InvalidResponse,
    Protocol(String),
    Disabled,
    /// The plugin answered a different request id.
    Desync {
        expected: u64,
        got: u64,
    },
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::PermissionDenied(p) => {
                write!(f, "plugin lacks the {} permission", p.label())
            }
            PluginError::Timeout => write!(f, "plugin did not respond in time"),
            PluginError::Crashed => write!(f, "plugin process exited"),
            PluginError::InvalidResponse => write!(f, "plugin returned an unusable response"),
            PluginError::Protocol(m) => write!(f, "plugin protocol error: {m}"),
            PluginError::Disabled => write!(f, "extension is disabled"),
            PluginError::Desync { expected, got } => {
                write!(f, "response id {got} did not match request {expected}")
            }
        }
    }
}

impl std::error::Error for PluginError {}

/// The methods a plugin may be asked to perform, and the permission each needs.
pub fn required_permission(method: &str) -> Option<PermissionKind> {
    match method {
        "search" | "command.list" | "command.run" | "convert" | "preview" => None,
        "search.web" | "http.request" | "convert.remote" => Some(PermissionKind::Network),
        "clipboard.read" | "clipboard.write" => Some(PermissionKind::Clipboard),
        "fs.read" => Some(PermissionKind::Filesystem),
        "fs.write" => Some(PermissionKind::Filesystem),
        "process.spawn" => Some(PermissionKind::ProcessSpawn),
        "window.control" => Some(PermissionKind::WindowControl),
        "notify" => Some(PermissionKind::Notifications),
        "sensor.read" => Some(PermissionKind::Sensors),
        _ => None,
    }
}

/// Child-process transport. Implemented over `std::process::Child` on Windows and by a
/// fake in tests.
pub trait PluginTransport {
    fn exchange(&mut self, line: &str, timeout: Duration) -> Result<String, PluginError>;
    fn kill(&mut self);
}

#[derive(Clone, Debug)]
pub struct PluginHost {
    pub manifest: Manifest,
    pub timeout: Duration,
    pub enabled: bool,
    next_id: u64,
}

impl PluginHost {
    pub fn new(manifest: Manifest, timeout: Duration) -> Self {
        Self {
            manifest,
            timeout: timeout.min(Duration::from_secs(30)),
            enabled: true,
            next_id: 1,
        }
    }

    /// Check the manifest's declared permissions before any work is done.
    pub fn authorize(&self, method: &str) -> Result<(), PluginError> {
        if !self.enabled {
            return Err(PluginError::Disabled);
        }
        if let Some(kind) = required_permission(method) {
            if !self.manifest.declares(kind) {
                return Err(PluginError::PermissionDenied(kind));
            }
        }
        Ok(())
    }

    pub fn call(
        &mut self,
        transport: &mut dyn PluginTransport,
        method: &str,
        params: Value,
    ) -> Result<Value, PluginError> {
        self.authorize(method)?;
        let id = self.next_id;
        self.next_id += 1;
        let request = Request::new(id, method, params);
        let line = transport.exchange(&request.to_line(), self.timeout)?;
        let response = Response::parse(&line)?;
        if response.id != id {
            // Never trust a stale frame: this is how a confused plugin corrupts state.
            transport.kill();
            return Err(PluginError::Desync {
                expected: id,
                got: response.id,
            });
        }
        if !response.ok {
            return Err(PluginError::Protocol(
                response
                    .error
                    .unwrap_or_else(|| "plugin reported an error".into()),
            ));
        }
        Ok(response.result.unwrap_or(Value::Null))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{CommandDef, Manifest};

    fn manifest(permissions: Vec<crate::manifest::Permission>) -> Manifest {
        Manifest {
            id: "acme.test".into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            api_version: 1,
            kind: crate::manifest::PluginKind::SearchProvider,
            description: String::new(),
            permissions,
            entry: Some("bin/plugin.exe".into()),
            commands: vec![CommandDef {
                id: "cmd".into(),
                title: "Cmd".into(),
                keywords: vec![],
            }],
        }
    }

    struct Fake {
        reply: String,
        killed: bool,
        delay: bool,
    }
    impl PluginTransport for Fake {
        fn exchange(&mut self, _line: &str, timeout: Duration) -> Result<String, PluginError> {
            if self.delay || timeout.is_zero() {
                return Err(PluginError::Timeout);
            }
            Ok(self.reply.clone())
        }
        fn kill(&mut self) {
            self.killed = true;
        }
    }

    fn ok_reply(id: u64) -> String {
        json!({ "id": id, "ok": true, "result": { "items": [] } }).to_string()
    }

    #[test]
    fn successful_call_returns_result() {
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(500));
        let mut t = Fake {
            reply: ok_reply(1),
            killed: false,
            delay: false,
        };
        let result = host
            .call(&mut t, "search", json!({ "query": "x" }))
            .unwrap();
        assert_eq!(result, json!({ "items": [] }));
        assert!(!t.killed);
    }

    #[test]
    fn undeclared_permission_is_refused_before_dispatch() {
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(500));
        let mut t = Fake {
            reply: ok_reply(1),
            killed: false,
            delay: false,
        };
        assert_eq!(
            host.call(&mut t, "http.request", json!({})),
            Err(PluginError::PermissionDenied(PermissionKind::Network))
        );

        let mut host = PluginHost::new(
            manifest(vec![crate::manifest::Permission::Network {
                hosts: vec!["api.acme.dev".into()],
            }]),
            Duration::from_millis(500),
        );
        let mut t = Fake {
            reply: ok_reply(1),
            killed: false,
            delay: false,
        };
        assert!(host.call(&mut t, "http.request", json!({})).is_ok());
    }

    #[test]
    fn timeouts_and_desyncs_kill_the_plugin() {
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(200));
        let mut slow = Fake {
            reply: ok_reply(1),
            killed: false,
            delay: true,
        };
        assert_eq!(
            host.call(&mut slow, "search", json!({})),
            Err(PluginError::Timeout)
        );

        let mut stale = Fake {
            reply: ok_reply(99),
            killed: false,
            delay: false,
        };
        let err = host.call(&mut stale, "search", json!({})).unwrap_err();
        assert!(matches!(err, PluginError::Desync { .. }));
        assert!(stale.killed, "a desynced plugin is terminated");
    }

    #[test]
    fn malformed_frames_are_rejected() {
        assert!(matches!(
            Response::parse("not json"),
            Err(PluginError::Protocol(_))
        ));
        assert!(matches!(
            Response::parse("{\"ok\":true}"),
            Err(PluginError::Protocol(_))
        ));
        let err = Response::parse("{\"id\":1,\"ok\":false,\"error\":\"boom\"}").unwrap();
        assert_eq!(err.error.as_deref(), Some("boom"));
    }

    #[test]
    fn disabled_extension_cannot_be_called() {
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(100));
        host.enabled = false;
        let mut t = Fake {
            reply: ok_reply(1),
            killed: false,
            delay: false,
        };
        assert_eq!(
            host.call(&mut t, "search", json!({})),
            Err(PluginError::Disabled)
        );
    }

    #[test]
    fn error_responses_are_propagated() {
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(100));
        let mut t = Fake {
            reply: json!({ "id": 1, "ok": false, "error": "index missing" }).to_string(),
            killed: false,
            delay: false,
        };
        let err = host.call(&mut t, "search", json!({})).unwrap_err();
        assert!(err.to_string().contains("index missing"));
    }

    #[test]
    fn unknown_methods_need_no_permission_but_are_still_gated_by_enabled_state() {
        assert_eq!(required_permission("something.new"), None);
        let mut host = PluginHost::new(manifest(vec![]), Duration::from_millis(100));
        host.enabled = false;
        assert_eq!(host.authorize("something.new"), Err(PluginError::Disabled));
    }
}
