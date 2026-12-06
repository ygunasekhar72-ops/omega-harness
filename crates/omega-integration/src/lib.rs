//! Cross-subsystem integration evidence. All tests use deterministic fixtures.

#[cfg(test)]
mod tests {
    use omega_agent::{
        AgentRuntime,
        fixture_model::FixtureModel,
        task::{AgentTask, ContextBudget},
        tools::ToolRegistry,
    };
    use omega_capabilities::GapReason;
    use omega_evolution::{
        AgentProposalApi, GovernanceConfig, ImprovementLevel, ImprovementProposal, ProposalState,
        TrustedProposalApi,
    };
    use omega_memory::{MemoryRecord, MemoryScope, MemoryStore, Verification};
    use omega_policy::{
        AuthorizationRequest, Decision, Origin, PermissionScope, Policy, PolicyFile,
    };
    use omega_protocol::{LocalProtocolServer, PROTOCOL_VERSION, RequestEnvelope};
    use omega_provider::model::{CanonicalResponse, CompletionReason, ToolCall, Usage};
    use omega_repository::RepositoryIndex;
    use omega_storage::Database;
    use omega_types::{ModelId, OperationId, UserSessionId};
    use omega_update::TrustedReleaseGate;
    use serde_json::json;
    use sha2::Digest;
    use std::{
        path::{Path, PathBuf},
        sync::{Arc, Mutex},
    };

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("omega-e2e-{label}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create");
        path
    }

    fn policy_for(root: &Path, tools: Vec<String>) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_workspace_roots: vec![root.to_string_lossy().into_owned()],
            allowed_tool_ids: tools,
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    fn response(tool: Option<ToolCall>, text: &str) -> CanonicalResponse {
        CanonicalResponse {
            id: "fixture".to_owned(),
            model: ModelId::new(),
            text: Some(text.to_owned()),
            tool_calls: tool.into_iter().collect(),
            finish_reason: CompletionReason::Stop,
            usage: Some(Usage {
                input_tokens: 10,
                output_tokens: 5,
                total_tokens: None,
            }),
        }
    }

    #[tokio::test]
    async fn end_to_end_task_with_repository_memory_and_checkpoint() {
        let root = temp_dir("e2e");
        std::fs::write(root.join("notes.txt"), b"integration payload").expect("write");
        let policy = policy_for(
            &root,
            vec!["file.read".to_owned(), "workspace.list".to_owned()],
        );
        let tools = ToolRegistry::new(&root, 4096).expect("tools");
        let model = FixtureModel::from_responses(vec![
            response(
                Some(ToolCall {
                    id: "call-1".to_owned(),
                    name: "file.read".to_owned(),
                    arguments: json!({"path": "notes.txt"}),
                }),
                "",
            ),
            response(None, "read: integration payload"),
        ]);
        let mut db = Database::open_in_memory().expect("db");
        db.migrate().expect("migrate");
        let runtime = AgentRuntime::new(
            policy,
            tools,
            Box::new(model),
            ModelId::new(),
            ContextBudget::new(4_096).expect("budget"),
            4,
            Some(Arc::new(Mutex::new(db))),
        )
        .expect("runtime");
        let mut task = AgentTask::new(
            UserSessionId::new(),
            None,
            "read notes.txt",
            vec!["observe payload".to_owned()],
        );
        let report = runtime.run(&mut task).await.expect("run");
        assert_eq!(report.state, omega_types::TaskState::Completed);
        assert_eq!(report.steps, 1);
        assert!(report.checkpoints >= 1);
        assert_eq!(
            report.final_answer.as_deref(),
            Some("read: integration payload")
        );

        let index = RepositoryIndex::build(&root, Default::default()).expect("index");
        assert!(
            index
                .search("notes", 10)
                .iter()
                .any(|hit| hit.path == "notes.txt")
        );

        let mut memory = MemoryStore::new();
        memory
            .add(
                MemoryRecord::new(
                    MemoryScope::UserGlobal,
                    None,
                    omega_memory::MemoryCategory::VerifiedRepositoryFact,
                    "integration payload present",
                    "e2e test",
                    Verification::Verified,
                )
                .expect("record"),
            )
            .expect("add");
        assert_eq!(memory.query(&Default::default()).len(), 1);
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[tokio::test]
    async fn failure_injection_hallucinated_tool_does_not_modify_workspace() {
        let root = temp_dir("failure");
        let file = root.join("notes.txt");
        std::fs::write(&file, b"unchanged").expect("write");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let tools = ToolRegistry::new(&root, 4096).expect("tools");
        let hallucination = || {
            response(
                Some(ToolCall {
                    id: "bad".to_owned(),
                    name: "delete.everything".to_owned(),
                    arguments: json!({"path": "notes.txt"}),
                }),
                "",
            )
        };
        let model = FixtureModel::from_responses(vec![hallucination(), hallucination()]);
        let runtime = AgentRuntime::new(
            policy,
            tools,
            Box::new(model),
            ModelId::new(),
            ContextBudget::new(4_096).expect("budget"),
            2,
            None,
        )
        .expect("runtime");
        let mut task = AgentTask::new(UserSessionId::new(), None, "attempt forbidden", Vec::new());
        let report = runtime.run(&mut task).await.expect("run");
        assert_eq!(report.state, omega_types::TaskState::PartiallyCompleted);
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "unchanged");
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn security_regressions_stay_denied() {
        let root = temp_dir("security");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let outside = temp_dir("outside");
        std::fs::write(outside.join("secret.txt"), b"secret").expect("write");
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", outside.join("secret.txt").display()),
        );
        assert_eq!(policy.decide(&request).decision(), Decision::Deny);

        let server = LocalProtocolServer::new("token-a", 1024).expect("server");
        let request = serde_json::to_string(&RequestEnvelope {
            version: PROTOCOL_VERSION,
            request_id: "r".to_owned(),
            method: "ping".to_owned(),
            params: json!({}),
            token: "token-b".to_owned(),
        })
        .expect("serialize");
        let err = server.handle(&request).expect_err("unauthorized");
        assert_eq!(err.code(), "protocol.unauthorized");

        let artifact = root.join("release.bin");
        std::fs::write(&artifact, b"candidate").expect("write");
        let gate = TrustedReleaseGate::new(Arc::new(Mutex::new(Default::default())));
        let id = gate
            .register_candidate(
                omega_types::ImprovementId::new(),
                omega_types::CandidateId::new(),
                "1.0.0",
                artifact,
                &format!("{:x}", sha2::Sha256::digest(b"candidate")),
            )
            .expect("register");
        assert_eq!(
            gate.activate(id).expect_err("unapproved").code(),
            "release.not_approved"
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
        std::fs::remove_dir_all(&outside).expect("cleanup");
    }

    #[test]
    fn migrations_are_idempotent_across_all_versions() {
        let mut db = Database::open_in_memory().expect("db");
        db.migrate().expect("first");
        let version = db.schema_version().expect("version");
        db.migrate().expect("second");
        assert_eq!(db.schema_version().expect("version again"), version);
        assert!(version >= 3);
    }

    #[test]
    fn improvement_lifecycle_and_continuation_are_preserved() {
        let store = Arc::new(Mutex::new(Default::default()));
        let agent = AgentProposalApi::new(
            Arc::clone(&store),
            GovernanceConfig {
                level: ImprovementLevel::CoreEngineering,
            },
        );
        let trusted = TrustedProposalApi::new(Arc::clone(&store));
        let task = omega_types::TaskId::new();
        let gap = agent
            .report_gap(task, None, GapReason::MissingCapability, "searched 20", 20)
            .expect("gap");
        let mut proposal = ImprovementProposal::new(gap.id, task, None, gap, "omega-agent::tools")
            .with_change("0.1.0", "add capability", "complete task")
            .with_acceptance(vec!["capability works".to_owned()]);
        proposal.required_permissions = vec![PermissionScope::WorkspaceRead];
        let id = agent.create(proposal).expect("create");
        agent
            .attach_evidence(id, "behavioural evaluation")
            .expect("evidence");
        let (_, state) = agent.inspect(id).expect("inspect");
        assert_eq!(state, ProposalState::Draft);
        for next in [
            ProposalState::Submitted,
            ProposalState::UnderReview,
            ProposalState::DevelopmentAuthorized,
            ProposalState::CandidateAvailable,
            ProposalState::ValidationPending,
            ProposalState::ValidationPassed,
            ProposalState::ApprovalPending,
            ProposalState::Approved,
        ] {
            trusted.transition(id, next).expect("transition");
        }
        assert_eq!(
            agent.inspect(id).expect("inspect").1,
            ProposalState::Approved
        );
    }
}
