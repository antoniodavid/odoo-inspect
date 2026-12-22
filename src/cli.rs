use crate::env_cmd::{build_env_report, render_env_text};
use crate::workspace::{resolve_workspace, WorkspaceOptions};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Json,
    Text,
}

#[derive(Debug, Parser)]
#[command(
    name = "odoo-inspect",
    version,
    about = "Fast, static, read-only CLI for inspecting Odoo 16-20 codebases"
)]
pub struct Cli {
    /// Target workspace or addon directory
    #[arg(long, default_value = ".", global = true)]
    pub root: PathBuf,

    /// Explicit odoo.conf path
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,

    /// Explicit addons_path entry (repeatable)
    #[arg(long = "addons-path", global = true)]
    pub addons_path: Vec<PathBuf>,

    /// Explicit Odoo core source directory (containing odoo/release.py)
    #[arg(long = "odoo-src", global = true)]
    pub odoo_src: Option<PathBuf>,

    /// Output format
    #[arg(long, value_enum, default_value = "json", global = true)]
    pub format: OutputFormat,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Detect Odoo version, edition, addons_path, Doodba remaps, and discrepancies
    Env,
}

pub fn run(cli: Cli) -> Result<i32, String> {
    let ws = resolve_workspace(&WorkspaceOptions {
        root: cli.root,
        config: cli.config,
        addons_path: cli.addons_path,
        odoo_src: cli.odoo_src,
    })?;

    match cli.command {
        Commands::Env => {
            let report = build_env_report(&ws);
            match cli.format {
                OutputFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&report)
                            .map_err(|e| format!("json serialization failed: {e}"))?
                    );
                }
                OutputFormat::Text => {
                    println!("{}", render_env_text(&report));
                }
            }
            Ok(0)
        }
    }
}
