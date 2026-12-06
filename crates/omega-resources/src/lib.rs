//! Unified, hierarchical resource accounting.
//!
//! Cost units are estimates for budgeting, never authoritative billing.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde::Serialize;
use std::sync::Mutex;

/// A metered resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Resource {
    ModelRequests,
    InputTokens,
    OutputTokens,
    CostEstimate,
    ConcurrentAgents,
    ConcurrentProcesses,
    BrowserSessions,
    OutputBytes,
    NetworkRequests,
    DurationMs,
}

/// Explicit ceilings. Zero means "not permitted".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResourceLimits {
    pub model_requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_estimate: u64,
    pub concurrent_agents: u64,
    pub concurrent_processes: u64,
    pub browser_sessions: u64,
    pub output_bytes: u64,
    pub network_requests: u64,
    pub duration_ms: u64,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            model_requests: 100,
            input_tokens: 2_000_000,
            output_tokens: 200_000,
            cost_estimate: 10_000,
            concurrent_agents: 4,
            concurrent_processes: 8,
            browser_sessions: 2,
            output_bytes: 64 * 1024 * 1024,
            network_requests: 100,
            duration_ms: 3_600_000,
        }
    }
}

impl ResourceLimits {
    /// Returns the ceiling for one resource.
    pub fn ceiling(&self, resource: Resource) -> u64 {
        match resource {
            Resource::ModelRequests => self.model_requests,
            Resource::InputTokens => self.input_tokens,
            Resource::OutputTokens => self.output_tokens,
            Resource::CostEstimate => self.cost_estimate,
            Resource::ConcurrentAgents => self.concurrent_agents,
            Resource::ConcurrentProcesses => self.concurrent_processes,
            Resource::BrowserSessions => self.browser_sessions,
            Resource::OutputBytes => self.output_bytes,
            Resource::NetworkRequests => self.network_requests,
            Resource::DurationMs => self.duration_ms,
        }
    }

    fn ceiling_mut(&mut self, resource: Resource) -> &mut u64 {
        match resource {
            Resource::ModelRequests => &mut self.model_requests,
            Resource::InputTokens => &mut self.input_tokens,
            Resource::OutputTokens => &mut self.output_tokens,
            Resource::CostEstimate => &mut self.cost_estimate,
            Resource::ConcurrentAgents => &mut self.concurrent_agents,
            Resource::ConcurrentProcesses => &mut self.concurrent_processes,
            Resource::BrowserSessions => &mut self.browser_sessions,
            Resource::OutputBytes => &mut self.output_bytes,
            Resource::NetworkRequests => &mut self.network_requests,
            Resource::DurationMs => &mut self.duration_ms,
        }
    }

    /// Creates limits no larger than the parent's ceilings.
    pub fn bounded_by(mut self, parent: &ResourceLimits) -> Self {
        for resource in [
            Resource::ModelRequests,
            Resource::InputTokens,
            Resource::OutputTokens,
            Resource::CostEstimate,
            Resource::ConcurrentAgents,
            Resource::ConcurrentProcesses,
            Resource::BrowserSessions,
            Resource::OutputBytes,
            Resource::NetworkRequests,
            Resource::DurationMs,
        ] {
            let ceiling = self.ceiling(resource);
            let maximum = parent.ceiling(resource);
            if ceiling > maximum {
                *self.ceiling_mut(resource) = maximum;
            }
        }
        self
    }
}

/// One hierarchical budget account.
pub struct ResourceAccount {
    limits: ResourceLimits,
    usage: Mutex<Vec<(Resource, u64)>>,
    children: Mutex<Vec<ResourceLimits>>,
}

impl ResourceAccount {
    /// Creates an account with explicit limits.
    pub fn new(limits: ResourceLimits) -> Self {
        Self {
            limits,
            usage: Mutex::new(Vec::new()),
            children: Mutex::new(Vec::new()),
        }
    }

    /// Returns the account's limits.
    pub fn limits(&self) -> &ResourceLimits {
        &self.limits
    }

    /// Consumes `amount` of a resource, or fails without changing state.
    pub fn try_consume(&self, resource: Resource, amount: u64) -> Result<()> {
        let mut usage = self.usage.lock().map_err(|_| poisoned())?;
        let used = usage
            .iter()
            .find(|(kind, _)| *kind == resource)
            .map(|(_, value)| *value)
            .unwrap_or(0);
        let next = used.saturating_add(amount);
        if next > self.limits.ceiling(resource) {
            return Err(OmegaError::new(
                "resource.limit_exceeded",
                ErrorCategory::Resource,
                Retryability::AfterUserAction,
                "resource budget would be exceeded",
            )
            .with_context("resource", SafeValue::Code(format!("{resource:?}")))
            .with_context("ceiling", SafeValue::Count(self.limits.ceiling(resource))));
        }
        if let Some(entry) = usage.iter_mut().find(|(kind, _)| *kind == resource) {
            entry.1 = next;
        } else {
            usage.push((resource, next));
        }
        Ok(())
    }

    /// Releases a previously consumed amount (for concurrent resources).
    pub fn release(&self, resource: Resource, amount: u64) -> Result<()> {
        let mut usage = self.usage.lock().map_err(|_| poisoned())?;
        if let Some(entry) = usage.iter_mut().find(|(kind, _)| *kind == resource) {
            entry.1 = entry.1.saturating_sub(amount);
        }
        Ok(())
    }

    /// Reports consumption for one resource.
    pub fn used(&self, resource: Resource) -> u64 {
        self.usage
            .lock()
            .map(|usage| {
                usage
                    .iter()
                    .find(|(kind, _)| *kind == resource)
                    .map(|(_, value)| *value)
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// Creates a child account whose ceilings cannot exceed this account's.
    pub fn spawn_child(&self, limits: ResourceLimits) -> Result<ResourceAccount> {
        let bounded = limits.bounded_by(&self.limits);
        self.try_consume(Resource::ConcurrentAgents, 1)?;
        self.children
            .lock()
            .map_err(|_| poisoned())?
            .push(bounded.clone());
        Ok(ResourceAccount::new(bounded))
    }

    /// Number of child accounts created.
    pub fn child_count(&self) -> usize {
        self.children
            .lock()
            .map(|children| children.len())
            .unwrap_or(0)
    }
}

fn poisoned() -> OmegaError {
    OmegaError::new(
        "resource.poisoned",
        ErrorCategory::Internal,
        Retryability::Never,
        "resource account state was poisoned",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_limits_reject_before_mutating_state() {
        let account = ResourceAccount::new(ResourceLimits {
            output_tokens: 10,
            ..Default::default()
        });
        account
            .try_consume(Resource::OutputTokens, 7)
            .expect("first");
        assert_eq!(
            account
                .try_consume(Resource::OutputTokens, 4)
                .expect_err("limit")
                .code(),
            "resource.limit_exceeded"
        );
        assert_eq!(account.used(Resource::OutputTokens), 7);
    }

    #[test]
    fn child_ceiling_cannot_exceed_parent() {
        let parent = ResourceAccount::new(ResourceLimits {
            output_tokens: 100,
            concurrent_agents: 2,
            ..Default::default()
        });
        let child = parent
            .spawn_child(ResourceLimits {
                output_tokens: 500,
                ..Default::default()
            })
            .expect("child");
        assert_eq!(child.limits().output_tokens, 100);
        assert_eq!(parent.child_count(), 1);
        assert_eq!(parent.used(Resource::ConcurrentAgents), 1);
    }

    #[test]
    fn zero_ceiling_denies_every_consumption() {
        let account = ResourceAccount::new(ResourceLimits {
            network_requests: 0,
            ..Default::default()
        });
        assert!(account.try_consume(Resource::NetworkRequests, 1).is_err());
    }
}
