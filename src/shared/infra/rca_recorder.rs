use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::shared::domain::rca::{AppError, DiagnosticIncident, DiagnosticSeverity};
use crate::shared::ports::DiagnosticsPort;

const MAX_INCIDENTS: usize = 25;

pub struct RcaRecorder {
    incidents: RwLock<VecDeque<DiagnosticIncident>>,
    last_rtt_ms: AtomicU64,
}

impl RcaRecorder {
    pub fn new() -> Self {
        Self {
            incidents: RwLock::new(VecDeque::with_capacity(MAX_INCIDENTS)),
            last_rtt_ms: AtomicU64::new(u64::MAX),
        }
    }
}

impl Default for RcaRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticsPort for RcaRecorder {
    fn record(&self, incident: DiagnosticIncident) {
        match incident.severity {
            DiagnosticSeverity::Error => tracing::error!(
                code = ?incident.code,
                layer = ?incident.layer,
                correlation_id = %incident.correlation_id,
                evidence = %incident.evidence,
                "{}",
                incident.root_cause
            ),
            DiagnosticSeverity::Warning => tracing::warn!(
                code = ?incident.code,
                layer = ?incident.layer,
                correlation_id = %incident.correlation_id,
                evidence = %incident.evidence,
                "{}",
                incident.root_cause
            ),
            DiagnosticSeverity::Info => tracing::info!(
                code = ?incident.code,
                layer = ?incident.layer,
                correlation_id = %incident.correlation_id,
                evidence = %incident.evidence,
                "{}",
                incident.root_cause
            ),
        }

        if let Ok(mut guard) = self.incidents.write() {
            if guard.len() >= MAX_INCIDENTS {
                guard.pop_back();
            }
            guard.push_front(incident);
        }
    }

    fn recent_incidents(&self) -> Vec<DiagnosticIncident> {
        self.incidents
            .read()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn last_rtt_ms(&self) -> Option<u64> {
        let val = self.last_rtt_ms.load(Ordering::Relaxed);
        if val == u64::MAX {
            None
        } else {
            Some(val)
        }
    }

    fn set_last_rtt_ms(&self, rtt_ms: u64) {
        self.last_rtt_ms.store(rtt_ms, Ordering::Relaxed);
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let incident = self.into_incident();
        let status =
            StatusCode::from_u16(incident.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(incident)).into_response()
    }
}
