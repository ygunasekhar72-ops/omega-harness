//! Typed event envelopes and a bounded in-memory event log.

use omega_types::{CorrelationId, EventId, ProjectId, TaskId};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

/// Schema version of events produced by this crate.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// Kinds of internal events. Audit events are distinct from ordinary activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    TaskStateChanged,
    ApprovalDecided,
    ExecutionStarted,
    ExecutionFinished,
    VerificationRecorded,
    ProposalCreated,
    Audit,
}

/// Project, task, and correlation references attached to an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EventContext {
    /// Project the event belongs to, if any.
    pub project: Option<ProjectId>,
    /// Task the event belongs to, if any.
    pub task: Option<TaskId>,
    /// Correlation identifier shared across subsystems, if any.
    pub correlation: Option<CorrelationId>,
}

/// A typed event with provenance and correlation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEnvelope {
    id: EventId,
    event_type: EventKind,
    schema_version: u32,
    timestamp_ms: u64,
    origin: String,
    project: Option<ProjectId>,
    task: Option<TaskId>,
    correlation: Option<CorrelationId>,
    payload: serde_json::Value,
}

impl EventEnvelope {
    /// Creates a new event with the current schema version.
    pub fn new(
        id: EventId,
        event_type: EventKind,
        timestamp_ms: u64,
        origin: impl Into<String>,
        context: EventContext,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            id,
            event_type,
            schema_version: EVENT_SCHEMA_VERSION,
            timestamp_ms,
            origin: origin.into(),
            project: context.project,
            task: context.task,
            correlation: context.correlation,
            payload,
        }
    }

    /// Returns the event identifier.
    pub fn id(&self) -> EventId {
        self.id
    }

    /// Returns the event kind.
    pub fn event_type(&self) -> EventKind {
        self.event_type
    }

    /// Returns the schema version.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Returns the timestamp in milliseconds since the Unix epoch.
    pub fn timestamp_ms(&self) -> u64 {
        self.timestamp_ms
    }

    /// Returns the origin label.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Returns the project, if any.
    pub fn project(&self) -> Option<ProjectId> {
        self.project
    }

    /// Returns the task, if any.
    pub fn task(&self) -> Option<TaskId> {
        self.task
    }

    /// Returns the correlation identifier, if any.
    pub fn correlation(&self) -> Option<CorrelationId> {
        self.correlation
    }

    /// Returns the payload.
    pub fn payload(&self) -> &serde_json::Value {
        &self.payload
    }
}

/// A bounded, deduplicating in-memory event log.
///
/// This is a transient delivery surface. Durable persistence is provided by
/// `omega-storage`. Duplicate detection uses stable event identifiers.
#[derive(Debug)]
pub struct InMemoryEventLog {
    capacity: usize,
    events: VecDeque<EventEnvelope>,
    seen: HashSet<EventId>,
}

impl InMemoryEventLog {
    /// Creates a log that retains at most `capacity` events.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            events: VecDeque::new(),
            seen: HashSet::new(),
        }
    }

    /// Publishes an event. Returns false when the identifier was already seen.
    pub fn publish(&mut self, event: EventEnvelope) -> bool {
        if !self.seen.insert(event.id()) {
            return false;
        }
        if self.events.len() == self.capacity
            && let Some(old) = self.events.pop_front()
        {
            self.seen.remove(&old.id());
        }
        self.events.push_back(event);
        true
    }

    /// Returns the number of retained events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Returns true when no events are retained.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Returns an iterator over retained events in publish order.
    pub fn iter(&self) -> impl Iterator<Item = &EventEnvelope> {
        self.events.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: EventId) -> EventEnvelope {
        EventEnvelope::new(
            id,
            EventKind::Audit,
            1_700_000_000_000,
            "test",
            EventContext::default(),
            serde_json::json!({"message": "ok"}),
        )
    }

    #[test]
    fn envelope_carries_current_schema_version() {
        let event = sample(EventId::new());
        assert_eq!(event.schema_version(), EVENT_SCHEMA_VERSION);
        assert_eq!(event.event_type(), EventKind::Audit);
    }

    #[test]
    fn duplicate_identifiers_are_rejected() {
        let mut log = InMemoryEventLog::new(4);
        let id = EventId::new();
        assert!(log.publish(sample(id)));
        assert!(!log.publish(sample(id)));
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn log_is_bounded_and_evicts_dedup_state() {
        let mut log = InMemoryEventLog::new(2);
        let first = EventId::new();
        log.publish(sample(first));
        log.publish(sample(EventId::new()));
        log.publish(sample(EventId::new()));
        assert_eq!(log.len(), 2);
        // Evicted identifiers may be published again without false dedup.
        assert!(log.publish(sample(first)));
        assert_eq!(log.len(), 2);
    }
}
