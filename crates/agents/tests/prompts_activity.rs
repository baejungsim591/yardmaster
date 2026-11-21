//! Prompts and activity against the hand-written fixture tree in
//! `tests/fixtures/prompts/`. The fake tokens there (`ghp_Fake…`, `sk-proj-Fake…`)
//! stand in for credentials a user pasted into a prompt or an agent put on a command
//! line; every test asserts they never come out. Never copy a real history file or
//! transcript in here.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use yardmaster_agents::activity::{
    command_report, file_report, read_many, select, ActivityOptions, SessionActivity,
};
use yardmaster_agents::hygiene::{ActionKind, Risk};
use yardmaster_agents::prompts::{
    prompts, PromptCoverage, PromptOptions, PromptRoots, PromptSource,
};
use yardmaster_agents::{ClaudeCode, Codex, Session, Vendor};
use yardmaster_core::Agent;

const GH: &str = "ghp_FakeFakeFakeFakeFakeFakeFake00000000";
const SK: &str = "sk-proj-FakeFakeFake0123456789abcdefFAKE";
const CLAUDE_ID: &str = "11111111-2222-4333-8444-555555555555";
const CODEX_ID: &str = "66666666-7777-4888-8999-aaaaaaaaaaaa";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/prompts")
        .join(name)
}

fn roots() -> PromptRoots {
    PromptRoots {
        claude: Some(fixture("claude")),
        codex: Some(fixture("codex")),
        gemini: Some(fixture("gemini")),
    }
}

fn sessions() -> Vec<Session> {
    let mut out = ClaudeCode::at(fixture("claude"))
        .sessions()
        .unwrap()
        .sessions;
    out.extend(Codex::at(fixture("codex")).sessions().unwrap().sessions);
    out
}

fn assert_clean(text: &str) {
    assert!(!text.contains(GH), "GitHub token leaked: {text}");
    assert!(!text.contains(SK), "OpenAI key leaked: {text}");
    assert!(
        !text.contains("FakeFakeFake"),
        "token fragment leaked: {text}"
    );
}

#[test]
fn prompts_from_every_history_file_are_masked_and_linked() {
    let sessions = sessions();
    let report = prompts(&roots(), &sessions, &PromptOptions::default());

    assert_eq!(report.total, 7);
    assert_eq!(report.skipped_lines, 0);
    let coverage: Vec<(Agent, PromptCoverage, usize)> = report
        .agents
        .iter()
        .map(|a| (a.agent.clone(), a.coverage, a.count))
        .collect();
    assert_eq!(
        coverage,
        vec![
            (Agent::ClaudeCode, PromptCoverage::History, 3),
            (Agent::Codex, PromptCoverage::History, 2),
            (Agent::GeminiCli, PromptCoverage::History, 2),
        ]
    );
    for p in &report.prompts {
        assert_clean(&p.text);
        assert_eq!(p.source, PromptSource::History);
    }
    let json = serde_json::to_string(&report).unwrap();
    assert_clean(&json);
    assert!(
        !json.contains("pasted body"),
        "pasted contents are never read"
    );

    // Newest first: Codex (Nov 7, 17:08), then Claude (Nov 7, 00:3x), then Gemini (Nov 5).
    let agents: Vec<Agent> = report.prompts.iter().map(|p| p.agent.clone()).collect();
    assert_eq!(
        agents,
        vec![
            Agent::Codex,
            Agent::Codex,
            Agent::ClaudeCode,
            Agent::ClaudeCode,
            Agent::ClaudeCode,
            Agent::GeminiCli,
            Agent::GeminiCli,
        ]
    );
    assert_eq!(
        report.prompts[0].text,
        "Use OPENAI_API_KEY=*** for the client"
    );
    assert_eq!(report.prompts[3].text, "Push with GITHUB_TOKEN=*** please");

    // Codex records no folder: it comes from the session the id links to.
    let codex = &report.prompts[0];
    let linked = &sessions[codex.session.unwrap()];
    assert_eq!(linked.id, CODEX_ID);
    assert_eq!(codex.cwd.as_deref(), Some(Path::new("/tmp/cart")));

    // The pasted-text prompt has no session id: linked by folder and time.
    let pasted = &report.prompts[2];
    assert!(pasted.session_id.is_none());
    assert_eq!(sessions[pasted.session.unwrap()].id, CLAUDE_ID);

    // Gemini's folder comes from `.project_root`; no Gemini session was scanned.
    let gemini = &report.prompts[6];
    assert_eq!(gemini.cwd.as_deref(), Some(Path::new("/tmp/shop")));
    assert_eq!(gemini.session, None);

    assert_eq!(report.projects[0].cwd, PathBuf::from("/tmp/shop"));
    assert_eq!(report.projects[0].count, 5);
}

#[test]
fn agents_without_a_history_file_fall_back_to_first_prompts() {
    let sessions = sessions();
    let report = prompts(
        &PromptRoots::default(),
        &sessions,
        &PromptOptions {
            agent: Some(Agent::ClaudeCode),
            ..PromptOptions::default()
        },
    );
    assert_eq!(report.total, 1);
    assert_eq!(report.prompts[0].source, PromptSource::FirstPrompt);
    assert_eq!(report.prompts[0].text, "Set up the shop server");
    assert_eq!(
        report.agents.iter().map(|a| a.coverage).collect::<Vec<_>>(),
        vec![PromptCoverage::FirstPrompts, PromptCoverage::FirstPrompts]
    );
}

fn read_all(sessions: &[Session]) -> Vec<(usize, SessionActivity)> {
    let picked = select(sessions, &ActivityOptions::default());
    read_many(sessions, &picked)
        .into_iter()
        .map(|(i, a)| (i, a.unwrap()))
        .collect()
}

#[test]
fn commands_carry_risks_and_never_the_tokens() {
    let sessions = sessions();
    let read = read_all(&sessions);
    let refs: Vec<(usize, &SessionActivity)> = read.iter().map(|(i, a)| (*i, a)).collect();
    let report = command_report(&sessions, &refs, &ActivityOptions::default());

    assert_eq!(report.total, 4);
    assert_eq!(report.sessions, 2);
    assert!(report.untimed.is_empty(), "{:?}", report.untimed);
    for c in &report.commands {
        assert_clean(&c.text);
        assert!(c.timed);
    }
    assert_clean(&serde_json::to_string(&report).unwrap());
    assert_eq!(report.commands[0].agent, Agent::Codex);
    assert!(report.commands[0].text.contains("OPENAI_API_KEY=***"));
    let wipe = report
        .commands
        .iter()
        .find(|c| c.text.starts_with("rm -rf"))
        .unwrap();
    assert!(wipe.risks.contains(&Risk::Destructive));

    let risky = command_report(
        &sessions,
        &refs,
        &ActivityOptions {
            risky_only: true,
            ..ActivityOptions::default()
        },
    );
    assert_eq!(risky.total, report.risky);
    assert!(risky.commands.iter().all(|c| !c.risks.is_empty()));
}

#[test]
fn files_are_grouped_by_project_with_relative_patch_paths_resolved() {
    let sessions = sessions();
    let read = read_all(&sessions);
    let refs: Vec<(usize, &SessionActivity)> = read.iter().map(|(i, a)| (*i, a)).collect();
    let report = file_report(&sessions, &refs, &ActivityOptions::default());

    assert_eq!(report.files, 4);
    assert_eq!(report.changes, 5);
    let projects: Vec<Option<&Path>> = report
        .projects
        .iter()
        .map(|p| p.project.as_deref())
        .collect();
    assert_eq!(
        projects,
        vec![Some(Path::new("/tmp/cart")), Some(Path::new("/tmp/shop"))]
    );
    let cart: Vec<&Path> = report.projects[0]
        .files
        .iter()
        .map(|f| f.path.as_path())
        .collect();
    assert!(cart.contains(&Path::new("/tmp/cart/src/cart.ts")));
    assert!(cart.contains(&Path::new("/tmp/cart/src/cart.test.ts")));

    let shop = &report.projects[1];
    let server = &shop.files[0];
    assert_eq!(server.relative.as_deref(), Some(Path::new("server.js")));
    assert_eq!(server.changes, 2);
    assert_eq!(server.touches[0].kind, ActionKind::Edit);
    assert_eq!(server.touches[1].kind, ActionKind::Write);
    assert_eq!(sessions[server.touches[0].session].id, CLAUDE_ID);
}
