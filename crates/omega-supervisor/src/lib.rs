//! Minimal trusted supervisory boundary.
//!
//! IMPORTANT: this is an in-process API boundary. It is NOT an OS-level
//! adversarial security boundary. A process with local filesystem or process
//! authority can bypass it. See `docs/SUPERVISOR_BOUNDARY.md`.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{OperationId, ReleaseId};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

/// State owned by the supervisor.
#[derive(Debug, Default)]
pub struct SupervisorState {
    policy_version: u32,
    granted_operations: BTreeSet<OperationId>,
    authorized_releases: BTreeSet<ReleaseId>,
    autonomous_operations_enabled: bool,
}

/// Trusted supervisor. Only this type mutates protected state.
pub struct Supervisor {
    state: Arc<Mutex<SupervisorState>>,
}

impl Supervisor {
    /// Creates a supervisor with explicit policy version.
    pub fn new(policy_version: u32, autonomous_operations_enabled: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(SupervisorState {
                policy_version,
                autonomous_operations_enabled,
                ..Default::default()
            })),
        }
    }

    /// Grants one exact operation after checking the policy version.
    pub fn grant(&self, operation: OperationId, policy_version: u32) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| poisoned())?;
        if state.policy_version != policy_version {
            return Err(OmegaError::new(
                "supervisor.policy_stale",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "approval was issued against a different policy version",
            ));
        }
        state.granted_operations.insert(operation);
        Ok(())
    }

    /// Authorizes a release explicitly. No agent-facing path calls this.
    pub fn authorize_release(&self, release: ReleaseId) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| poisoned())?;
        state.authorized_releases.insert(release);
        Ok(())
    }

    /// Disables autonomous operations independently of the agent.
    pub fn disable_autonomous_operations(&self) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| poisoned())?
            .autonomous_operations_enabled = false;
        Ok(())
    }

    /// Verifies an approval before an action is allowed.
    pub fn verify_grant(&self, operation: OperationId) -> Result<()> {
        let state = self.state.lock().map_err(|_| poisoned())?;
        if !state.autonomous_operations_enabled {
            return Err(OmegaError::new(
                "supervisor.autonomous_disabled",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "autonomous operations are disabled",
            ));
        }
        if !state.granted_operations.contains(&operation) {
            return Err(OmegaError::new(
                "supervisor.grant_missing",
                ErrorCategory::Authorization,
                Retryability::AfterUserAction,
                "operation has no supervisor grant",
            ));
        }
        Ok(())
    }

    /// Returns a read-only view for application services.
    pub fn view(&self) -> SupervisorView {
        SupervisorView {
            state: Arc::clone(&self.state),
        }
    }
}

/// Agent-facing read-only view. No method mutates protected state.
#[derive(Debug, Clone)]
pub struct SupervisorView {
    state: Arc<Mutex<SupervisorState>>,
}

impl SupervisorView {
    /// Reports whether autonomous operations are enabled.
    pub fn autonomous_enabled(&self) -> Result<bool> {
        Ok(self
            .state
            .lock()
            .map_err(|_| poisoned())?
            .autonomous_operations_enabled)
    }

    /// Reports the protected policy version.
    pub fn policy_version(&self) -> Result<u32> {
        Ok(self.state.lock().map_err(|_| poisoned())?.policy_version)
    }

    /// Reports whether a release was authorized by the trusted path.
    pub fn release_authorized(&self, release: ReleaseId) -> Result<bool> {
        Ok(self
            .state
            .lock()
            .map_err(|_| poisoned())?
            .authorized_releases
            .contains(&release))
    }
}

/// Safe status snapshot for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupervisorStatus {
    pub policy_version: u32,
    pub autonomous_operations_enabled: bool,
    pub grants: usize,
    pub authorized_releases: usize,
}

impl SupervisorView {
    /// Produces a bounded status snapshot.
    pub fn status(&self) -> Result<SupervisorStatus> {
        let state = self.state.lock().map_err(|_| poisoned())?;
        Ok(SupervisorStatus {
            policy_version: state.policy_version,
            autonomous_operations_enabled: state.autonomous_operations_enabled,
            grants: state.granted_operations.len(),
            authorized_releases: state.authorized_releases.len(),
        })
    }
}

fn poisoned() -> OmegaError {
    OmegaError::new(
        "supervisor.poisoned",
        ErrorCategory::Internal,
        Retryability::Never,
        "supervisor state was poisoned",
    )
    .with_context("detail", SafeValue::Text("in-process boundary".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_view_cannot_grant_or_authorize() {
        let supervisor = Supervisor::new(1, true);
        let view = supervisor.view();
        let operation = OperationId::new();
        assert!(view.autonomous_enabled().expect("enabled"));
        assert!(supervisor.verify_grant(operation).is_err());
        supervisor.grant(operation, 1).expect("grant");
        supervisor.verify_grant(operation).expect("verified");
        assert_eq!(view.status().expect("status").grants, 1);
        supervisor.disable_autonomous_operations().expect("disable");
        assert!(supervisor.verify_grant(operation).is_err());
        assert!(!view.autonomous_enabled().expect("disabled"));
    }

    #[test]
    fn stale_policy_grants_are_rejected() {
        let supervisor = Supervisor::new(2, true);
        assert!(supervisor.grant(OperationId::new(), 1).is_err());
        let release = omega_types::ReleaseId::new();
        assert!(!supervisor.view().release_authorized(release).expect("view"));
        supervisor.authorize_release(release).expect("authorize");
        assert!(supervisor.view().release_authorized(release).expect("view"));
    }
}
