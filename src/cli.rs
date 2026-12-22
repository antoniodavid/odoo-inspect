use crate::env_cmd::{build_env_report, render_env_text};
use crate::graph::{render_deps_text, ModuleGraph};
use crate::model_cmd::{inspect_model, render_model_text, ModelQuery};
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
    /// Show transitive depends, auto_install bridges, and reverse dependents for a module
    Deps {
        /// Target Odoo module technical name
        module: String,
    },
    /// Trace _name/_inherit/_inherits chain, fields, methods, constraints, and ACLs for a model
    Model {
        /// Odoo model name (e.g. stock.move, sale.order)
        model: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Maximum model contributions to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Include files under tests/
        #[arg(long)]
        include_tests: bool,
    },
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
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_env_text(&report)),
            }
            Ok(0)
        }
        Commands::Deps { module } => {
            let graph = ModuleGraph::build(&ws);
            let report = graph.deps_report(&module)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_deps_text(&report)),
            }
            Ok(0)
        }
        Commands::Model {
            model,
            module,
            limit,
            include_tests,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_model(
                &graph,
                &ModelQuery {
                    model: &model,
                    scope_module: module.as_deref(),
                    limit,
                    include_tests,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_model_text(&report)),
            }
            Ok(0)
        }
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value)
            .map_err(|e| format!("json serialization failed: {e}"))?
    );
    Ok(())
}
