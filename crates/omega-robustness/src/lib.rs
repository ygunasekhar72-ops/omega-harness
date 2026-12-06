//! Deterministic robustness tests: invariants, adversarial inputs, and failure injection.
//!
//! A fixed-seed xorshift generator makes every case reproducible without an
//! external property-testing dependency.

#[cfg(test)]
mod tests {
    use omega_agent::task::AgentTask;
    use omega_config::OmegaConfig;
    use omega_context::{ContextAssembler, ContextFragment, SourcePriority};
    use omega_error::{ErrorCategory, OmegaError, Retryability, SafeValue};
    use omega_policy::{
        AuthorizationRequest, Decision, Origin, PermissionScope, Policy, PolicyFile,
    };
    use omega_types::{
        ActionRequest, Approval, ApprovalState, OperationId, TaskState, UserSessionId,
    };
    use serde_json::{Value, json};

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut value = self.0;
            value ^= value << 13;
            value ^= value >> 7;
            value ^= value << 17;
            self.0 = value;
            value
        }

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            let index = (self.next() as usize) % items.len();
            &items[index]
        }

        fn bytes(&mut self, limit: usize) -> Vec<u8> {
            let size = (self.next() as usize) % limit;
            (0..size).map(|_| self.next() as u8).collect()
        }
    }

    fn rng(seed: u64) -> Rng {
        Rng(seed | 1)
    }

    const STATES: [TaskState; 15] = [
        TaskState::Created,
        TaskState::ContextPreparing,
        TaskState::Planning,
        TaskState::Ready,
        TaskState::Running,
        TaskState::WaitingForApproval,
        TaskState::WaitingForCapability,
        TaskState::WaitingForSubagent,
        TaskState::Verifying,
        TaskState::Suspended,
        TaskState::Completed,
        TaskState::PartiallyCompleted,
        TaskState::Failed,
        TaskState::Cancelled,
        TaskState::Interrupted,
    ];

    #[test]
    fn all_state_pairs_are_safe_and_terminal_states_are_stable() {
        for from in STATES {
            for to in STATES {
                let result = from.transition(to);
                if from.is_terminal() {
                    assert!(result.is_err(), "terminal {from:?} must not transition");
                }
                if let Ok(next) = result {
                    assert!(!from.is_terminal());
                    assert_eq!(next, to);
                }
            }
        }
    }

    #[test]
    fn task_transition_sequences_never_panic() {
        let mut random = rng(0x51A7E);
        for _ in 0..1_000 {
            let mut task = AgentTask::new(UserSessionId::new(), None, "property", Vec::new());
            for _ in 0..20 {
                let target = *random.pick(&STATES);
                let _ = task.transition(target);
                if task.state.is_terminal() {
                    break;
                }
            }
            assert!(task.turns == 0);
        }
    }

    #[test]
    fn error_serialization_round_trips_for_arbitrary_safe_context() {
        let mut random = rng(0xC0FFEE);
        let categories = [
            ErrorCategory::Validation,
            ErrorCategory::Authorization,
            ErrorCategory::Storage,
            ErrorCategory::Unsupported,
        ];
        for _ in 0..500 {
            let bytes = random.bytes(80);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let error = OmegaError::new(
                "property.error",
                *random.pick(&categories),
                Retryability::Never,
                text.clone(),
            )
            .with_context("value", SafeValue::Text(text.clone()))
            .with_context("count", SafeValue::Count(random.next()));
            let encoded = serde_json::to_string(&error).expect("serialize");
            let decoded: OmegaError = serde_json::from_str(&encoded).expect("deserialize");
            assert_eq!(decoded.code(), "property.error");
            assert_eq!(decoded.context().len(), 2);
        }
    }

    #[test]
    fn untrusted_parser_inputs_never_panic() {
        let mut random = rng(0xBADF00D);
        for _ in 0..1_000 {
            let bytes = random.bytes(512);
            let _ = serde_json::from_slice::<Value>(&bytes);
            let _ = serde_json::from_slice::<OmegaConfig>(&bytes);
            let text = String::from_utf8_lossy(&bytes);
            let assembler = ContextAssembler::new(1_024).expect("budget");
            let _ = assembler.assemble(vec![ContextFragment::new(
                SourcePriority::Memory,
                "fuzz",
                text.clone(),
                true,
            )]);
        }
    }

    #[test]
    fn context_budgets_are_monotonic_and_bounded() {
        let mut random = rng(0xB0D6E7);
        for _ in 0..500 {
            let budget = 64 + random.next() % 4_096;
            let assembler = ContextAssembler::new(budget as u32).expect("budget");
            let fragments: Vec<ContextFragment> = (0..20)
                .map(|index| {
                    ContextFragment::new(
                        SourcePriority::Code,
                        format!("file-{index}"),
                        "x".repeat((random.next() % 200) as usize),
                        true,
                    )
                })
                .collect();
            let assembled = assembler.assemble(fragments);
            assert!(assembled.estimated_tokens <= budget as u32 + 4);
            assert!(!assembled.messages.is_empty());
            for dropped in assembled.dropped {
                assert!(dropped.starts_with("file-"));
            }
        }
    }

    #[test]
    fn policy_denies_unknown_scopes_and_unlisted_tools() {
        let mut random = rng(0xA1700D);
        let policy = Policy::from_file(&PolicyFile {
            version: 1,
            allowed_tool_ids: vec!["file.read".to_owned()],
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy");
        for _ in 0..500 {
            let id = format!("tool-{:x}", random.next());
            let request = AuthorizationRequest::new(
                OperationId::new(),
                Origin::Agent,
                PermissionScope::McpToolCall,
                id,
            );
            assert_eq!(policy.decide(&request).decision(), Decision::Deny);
        }
        let allowed = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::McpToolCall,
            "file.read",
        );
        assert_eq!(policy.decide(&allowed).decision(), Decision::Allow);
    }

    #[test]
    fn digest_binding_detects_any_request_modification() {
        let mut random = rng(0xD16E57);
        let tool: omega_types::ToolId = omega_types::ToolId::new();
        let mut first_digest = None;
        for _ in 0..200 {
            let arguments = json!({"path": format!("file-{:x}", random.next())});
            let request = ActionRequest::new(OperationId::new(), tool, None, arguments);
            let digest = request.digest();
            if let Some(previous) = first_digest {
                assert_ne!(previous, digest);
            }
            first_digest = Some(digest);
        }
    }

    #[test]
    fn approval_replay_is_always_rejected() {
        for _ in 0..200 {
            let task = omega_types::TaskId::new();
            let mut approval = Approval::new(
                omega_types::ApprovalId::new(),
                request_digest(task),
                "workspace.write",
                1,
                10_000,
            );
            assert_eq!(approval.state(), ApprovalState::Granted);
            approval.consume().expect("first consume");
            assert_eq!(
                approval.consume().expect_err("replay").code(),
                "approval.replay"
            );
        }
    }

    fn request_digest(task: omega_types::TaskId) -> omega_types::RequestDigest {
        omega_types::RequestDigest::compute(task.to_string().as_bytes())
    }
}
