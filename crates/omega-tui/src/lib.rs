//! Minimal flat, light claymorphism terminal presentation.
//!
//! Presentation only: this crate contains no agent behaviour and cannot
//! authorize anything. Output uses soft neutral surfaces, low-contrast borders,
//! a restrained accent and generous spacing.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability};

/// ANSI style tokens for the light claymorphism palette.
pub struct ClaymorphismTheme {
    /// Soft neutral surface (background).
    pub surface: &'static str,
    /// Slightly raised card surface.
    pub raised: &'static str,
    /// Low-contrast border.
    pub border: &'static str,
    /// Restrained accent.
    pub accent: &'static str,
    /// Secondary text.
    pub muted: &'static str,
    /// Reset sequence.
    pub reset: &'static str,
}

impl Default for ClaymorphismTheme {
    fn default() -> Self {
        Self {
            surface: "\x1b[48;5;255m",
            raised: "\x1b[48;5;254m",
            border: "\x1b[38;5;250m",
            accent: "\x1b[38;5;110m",
            muted: "\x1b[38;5;245m",
            reset: "\x1b[0m",
        }
    }
}

/// Observable dashboard state supplied by application services.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct DashboardState {
    /// Session label.
    pub session: String,
    /// Task objective.
    pub objective: String,
    /// Task lifecycle label.
    pub task_state: String,
    /// Completed requirement labels.
    pub requirements_done: Vec<String>,
    /// Pending requirement labels.
    pub requirements_pending: Vec<String>,
    /// Recent tool activity lines.
    pub tool_activity: Vec<String>,
    /// Pending approval labels.
    pub approvals: Vec<String>,
    /// Plan step labels.
    pub plan: Vec<String>,
    /// Active subagent labels.
    pub subagents: Vec<String>,
    /// Diagnostic lines.
    pub diagnostics: Vec<String>,
    /// Improvement proposal labels.
    pub improvements: Vec<String>,
}

impl DashboardState {
    /// Creates a state with a session and objective.
    pub fn new(session: impl Into<String>, objective: impl Into<String>) -> Self {
        Self {
            session: session.into(),
            objective: objective.into(),
            ..Default::default()
        }
    }
}

/// Renders a bounded dashboard view.
pub fn render(state: &DashboardState, theme: &ClaymorphismTheme) -> Result<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "{}OMEGA · local harness{}",
        theme.accent, theme.reset
    ));
    lines.push(format!(
        "{}Session: {}   State: {}{}",
        theme.muted, state.session, state.task_state, theme.reset
    ));
    lines.push(format!(
        "{}Objective: {}{}",
        theme.surface, state.objective, theme.reset
    ));
    section(
        &mut lines,
        theme,
        "Requirements",
        &state.requirements_done,
        &state.requirements_pending,
    );
    section(
        &mut lines,
        theme,
        "Tool activity",
        &state.tool_activity,
        &[],
    );
    section(&mut lines, theme, "Plan", &state.plan, &[]);
    section(&mut lines, theme, "Subagents", &state.subagents, &[]);
    section(&mut lines, theme, "Approvals", &state.approvals, &[]);
    section(&mut lines, theme, "Improvements", &state.improvements, &[]);
    section(&mut lines, theme, "Diagnostics", &state.diagnostics, &[]);
    let rendered = lines.join("\n");
    if rendered.len() > 65_536 {
        return Err(OmegaError::new(
            "tui.output_too_large",
            ErrorCategory::Resource,
            Retryability::Never,
            "dashboard exceeds the presentation budget",
        ));
    }
    Ok(rendered)
}

fn section(
    lines: &mut Vec<String>,
    theme: &ClaymorphismTheme,
    title: &str,
    primary: &[String],
    secondary: &[String],
) {
    lines.push(format!("{}{}{}", theme.border, "─".repeat(40), theme.reset));
    lines.push(format!("{}{}{}", theme.accent, title, theme.reset));
    if primary.is_empty() && secondary.is_empty() {
        lines.push(format!("{}  —{}", theme.muted, theme.reset));
        return;
    }
    for item in primary.iter().take(20) {
        lines.push(format!("{}  ● {}{}", theme.raised, item, theme.reset));
    }
    for item in secondary.iter().take(20) {
        lines.push(format!("{}  ○ {}{}", theme.muted, item, theme.reset));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_is_flat_light_and_bounded() {
        let mut state = DashboardState::new("session-1", "inspect project");
        state.task_state = "running".to_owned();
        state.requirements_done.push("read files".to_owned());
        state.requirements_pending.push("write report".to_owned());
        state.tool_activity.push("file.read notes.txt".to_owned());
        state.approvals.push("approval-1".to_owned());
        let rendered = render(&state, &ClaymorphismTheme::default()).expect("render");
        for expected in [
            "OMEGA",
            "Session:",
            "Requirements",
            "read files",
            "write report",
            "Tool activity",
            "Approvals",
        ] {
            assert!(rendered.contains(expected));
        }
        assert!(rendered.contains("\x1b[48;5;255m"));
        assert!(rendered.len() < 65_536);
    }

    #[test]
    fn oversized_state_is_rejected() {
        let mut state = DashboardState::new("s", "o");
        state.diagnostics = vec!["x".repeat(10_000); 100];
        assert!(render(&state, &ClaymorphismTheme::default()).is_err());
    }
}
