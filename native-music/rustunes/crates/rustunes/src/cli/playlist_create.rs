//! CLI interface for reviewed ordinary playlist creation.
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
};

#[derive(Args)]
pub(super) struct Options {
    /// Save the exact playlist creation proposal without writing to the phone.
    #[arg(long)]
    dry_run: bool,
    /// Existing per-device journal. Defaults to this tool's private state.
    #[arg(long)]
    journal: Option<PathBuf>,
    #[arg(long)]
    state_dir: Option<PathBuf>,
    /// Also save the complete selection to this new file.
    #[arg(long)]
    output: Option<PathBuf>,
    /// Confirm the exact printed selection without an interactive prompt.
    #[arg(long)]
    yes: bool,
    #[arg(long, default_value = "rustunes")]
    host_name: String,
    /// Maximum seconds for the fresh capture and complete readback.
    #[arg(long, default_value_t = 1800, value_parser = clap::value_parser!(u64).range(1..=1800))]
    seconds: u64,
}

impl Options {
    pub(super) fn state_dir(&self) -> Option<&Path> {
        self.state_dir.as_deref()
    }
}

pub(super) async fn run(
    name: String,
    playlist_id: Option<u64>,
    tracks: Vec<u64>,
    options: Options,
    engine: &crate::engine::Engine,
) -> Result<bool> {
    let request = crate::engine::execution::playlist_create::Options {
        name,
        playlist_id,
        track_ids: tracks,
        journal: options.journal,
        state_dir: options
            .state_dir
            .map(Ok)
            .unwrap_or_else(super::default_state_directory)?,
        output: options.output,
        host_name: options.host_name,
        seconds: options.seconds,
        dry_run: options.dry_run,
    };
    let yes = options.yes;
    let outcome = engine
        .scope(Box::pin(crate::engine::execution::playlist_create::run(
            request,
            engine,
            |descriptor, path| render_selection(descriptor, path),
            |selection| confirm(selection, yes),
        )))
        .await?;
    if super::machine::enabled() {
        let report = match &outcome {
            crate::engine::execution::playlist_create::Outcome::Created {
                playlist_id,
                tracks,
            } => json!({
                "outcome":"created",
                "playlist_id":format!("{playlist_id:016x}"),
                "tracks":tracks,
            }),
            crate::engine::execution::playlist_create::Outcome::Blocked => {
                json!({"outcome":"blocked"})
            }
            crate::engine::execution::playlist_create::Outcome::Preview => {
                json!({"outcome":"preview"})
            }
            crate::engine::execution::playlist_create::Outcome::Cancelled => {
                json!({"outcome":"cancelled"})
            }
        };
        super::machine::report("playlist_creation", &report)?;
        super::machine::outcome(match outcome {
            crate::engine::execution::playlist_create::Outcome::Blocked => "blocked",
            crate::engine::execution::playlist_create::Outcome::Preview => "preview",
            crate::engine::execution::playlist_create::Outcome::Cancelled => "cancelled",
            crate::engine::execution::playlist_create::Outcome::Created { .. } => "created",
        });
    }
    Ok(matches!(
        outcome,
        crate::engine::execution::playlist_create::Outcome::Preview
            | crate::engine::execution::playlist_create::Outcome::Created { .. }
    ))
}

fn render_selection(descriptor: &Value, path: &Path) -> Result<()> {
    if super::machine::enabled() {
        super::machine::report("playlist_creation_selection", descriptor)?;
        return Ok(());
    }
    println!("iPhone 音樂播放清單新增預覽（不刪歌曲或音訊檔）");
    println!(
        "清單：{:?}  ID：{}",
        descriptor["playlist"]["name"], descriptor["playlist"]["id"]
    );
    for track in descriptor["tracks"].as_array().context("歌曲預覽不存在")? {
        println!(
            "歌曲 {}：{:?} — {:?}（{:?}）",
            track["id"], track["title"], track["artist"], track["album"]
        );
    }
    for blocker in descriptor["blockers"]
        .as_array()
        .context("阻擋資訊不存在")?
    {
        println!("阻擋：{}", blocker.as_str().context("阻擋文字無效")?);
    }
    println!("預覽檔：{}", path.display());
    Ok(())
}

fn confirm(
    selection: crate::engine::execution::playlist_create::Confirmation<'_>,
    yes: bool,
) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    let prompt = format!(
        "在 iPhone 上新增播放清單「{}」，包含 {} 首歌曲？這只新增清單與成員關聯。",
        selection.name, selection.tracks
    );
    if super::machine::enabled() {
        return super::machine::confirm(
            "create_playlist",
            prompt,
            json!({
                "playlist_id":format!("{:016x}", selection.playlist_id),
                "name":selection.name,
                "tracks":selection.tracks,
                "selection":selection.selection,
            }),
        );
    }
    ensure!(
        std::io::stdin().is_terminal(),
        "非互動新增需要 --yes；請先使用 --dry-run 檢視預覽"
    );
    eprint!("{prompt} [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}
