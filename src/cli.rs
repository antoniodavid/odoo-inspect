use crate::actions_cmd::{inspect_actions, render_actions_text};
use crate::automations_cmd::{inspect_automations, render_automations_text, AutomationsQuery};
use crate::compat_cmd::{check_compat, render_compat_text, to_view as compat_to_view};
use crate::config_cmd::{inspect_config, render_config_text, ConfigQuery};
use crate::env_cmd::{build_env_report, render_env_text};
use crate::graph::{render_deps_text, ModuleGraph};
use crate::model_cmd::{
    apply_model_filter, inspect_model, render_model_text, ModelQuery, ModelSection,
};
use crate::owl_cmd::{inspect_owl, render_owl_text, OwlQuery};
use crate::routes_cmd::{inspect_routes, render_routes_text, RoutesQuery};
use crate::security_cmd::{inspect_security, render_security_text};
use crate::symbol_cmd::{inspect_field, inspect_method, render_field_text, render_method_text};
use crate::verify_cmd::{
    render_compat_sarif, render_verify_refs_sarif, render_verify_sarif, render_verify_text,
    render_verify_views_sarif, run_verify, to_view as verify_to_view,
};
use crate::verify_views_cmd::{render_verify_views_text, verify_views};
use crate::workspace::{render_odools_toml, resolve_workspace, WorkspaceOptions};
use crate::xml_index::{
    inspect_model_views, inspect_xml_chain, render_verify_refs_text, render_views_text,
    render_xml_text, verify_refs,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Json,
    JsonCompact,
    Text,
    Sarif,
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
    #[arg(long, value_enum, default_value = "json-compact", global = true)]
    pub format: OutputFormat,

    /// Maximum worker threads (default: min(CPU cores, 4); overrides ODOO_INSPECT_JOBS / RAYON_NUM_THREADS)
    #[arg(short = 'j', long, global = true)]
    pub jobs: Option<usize>,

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
        /// Include the full search_universe array (names, versions, and resolved paths)
        #[arg(long)]
        with_universe: bool,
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
        /// Show only contributions belonging to modules under --root
        #[arg(long)]
        only_local: bool,
        /// Include only selected section(s): fields, methods, constraints, acls (comma-separated or repeatable)
        #[arg(long, value_enum, value_delimiter = ',')]
        section: Vec<ModelSection>,
        /// Return inheritance chain and member counts without listing fields/methods/constraints/ACLs
        #[arg(long)]
        summary: bool,
    },
    /// Trace full view/QWeb template inheritance tree (ancestors, descendants, xpath, t-call)
    Xml {
        /// XML ID (module.xml_id, or xml_id with --module)
        xmlid: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
    },
    /// Run verify-refs + verify-views (and optional check-compat) in one CI gate (exit 1 on errors)
    Verify {
        /// Target Odoo module technical name
        module: String,
        /// Optional target Odoo series to also run check-compat (e.g. 20.0)
        #[arg(long)]
        target: Option<String>,
    },
    /// Verify ref, inherit_id, t-call, model, and ACL CSV references in a module (exit 1 on errors)
    VerifyRefs {
        /// Target Odoo module technical name
        module: String,
    },
    /// Verify view <field name="..."> and simple <xpath>/position= targets against depends closure (exit 1 on errors)
    VerifyViews {
        /// Target Odoo module technical name
        module: String,
    },
    /// Trace a field's overrides, reactive decorators (@api.depends/constrains/onchange), and view usages
    Field {
        /// Target field formatted as <model>.<field>
        target: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Show only definitions, reactive methods, and view usages under --root
        #[arg(long)]
        only_local: bool,
    },
    /// Trace a method's topological override chain and super() calls
    Method {
        /// Target method formatted as <model>.<method>
        target: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Show only overrides under --root (preserving full-chain super() break checks)
        #[arg(long)]
        only_local: bool,
    },
    /// List all views for a model grouped by view type with full inheritance trees
    Views {
        /// Odoo model name (e.g. sale.order, stock.picking)
        model: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Keep only views under --root and their required parent chains
        #[arg(long)]
        only_local: bool,
    },
    /// Show ACL rows, ir.rule record rules, and field groups= for a model
    Security {
        /// Odoo model name (e.g. agent.approval, stock.picking)
        model: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Show only ACLs, record rules, and field groups under --root
        #[arg(long)]
        only_local: bool,
    },
    /// Show menus (breadcrumbs), window/server/client actions, and reports for a model
    Actions {
        /// Odoo model name (e.g. stock.picking, agent.goal)
        model: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Show only local menus/actions/reports (plus actions referenced by local menus)
        #[arg(long)]
        only_local: bool,
    },
    /// Inspect asset bundles, OWL components, registry entries, patches, and client QWeb templates
    Owl {
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Filter asset entries by bundle name (e.g. web.assets_backend)
        #[arg(long)]
        bundle: Option<String>,
        /// Filter components, registries, patches, and templates by substring
        #[arg(long)]
        symbol: Option<String>,
        /// Show only entries belonging to modules under --root
        #[arg(long)]
        only_local: bool,
        /// Scan the full workspace instead of defaulting to local addons
        #[arg(long)]
        all: bool,
    },
    /// Inventory HTTP/JSON-RPC controller routes, security flags, and route overrides/collisions
    Routes {
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Filter routes by URL path prefix or substring
        #[arg(long)]
        path: Option<String>,
        /// Show only local routes (while preserving collision detection against external modules)
        #[arg(long)]
        only_local: bool,
        /// Scan the full workspace instead of defaulting to local addons
        #[arg(long)]
        all: bool,
    },
    /// Inventory ir.cron, mail.template, base.automation, and TransientModel wizards
    Automations {
        /// Filter entries associated with this model
        #[arg(long)]
        model: Option<String>,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Show only entries belonging to modules under --root
        #[arg(long)]
        only_local: bool,
        /// Scan the full workspace instead of defaulting to local addons
        #[arg(long)]
        all: bool,
    },
    /// Check module compatibility against a target Odoo series (exit 1 on breaking errors)
    CheckCompat {
        /// Target Odoo module technical name
        module: String,
        /// Target Odoo series (e.g. 17.0, 18.0, 19.0, 20.0)
        #[arg(long, default_value = "20.0")]
        target: String,
    },
    /// Inventory ir.config_parameter XML records, res.config.settings fields, and get_param/set_param calls
    Config {
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
        /// Filter occurrences by key substring
        #[arg(long)]
        key: Option<String>,
        /// Show only entries belonging to modules under --root
        #[arg(long)]
        only_local: bool,
        /// Scan the full workspace instead of defaulting to local addons
        #[arg(long)]
        all: bool,
    },
    /// Print a ready-to-use odools.toml configuration resolved from the current workspace
    InitOdools,
}

pub fn resolve_thread_count(cli_jobs: Option<usize>) -> usize {
    if let Some(n) = cli_jobs.filter(|&n| n > 0) {
        return n;
    }
    if let Some(n) = std::env::var("ODOO_INSPECT_JOBS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
    {
        return n;
    }
    if let Some(n) = std::env::var("RAYON_NUM_THREADS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
    {
        return n;
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(4)
}

fn configure_thread_pool(cli_jobs: Option<usize>) {
    let threads = resolve_thread_count(cli_jobs);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();
}

pub fn run(cli: Cli) -> Result<i32, String> {
    configure_thread_pool(cli.jobs);
    let ws = resolve_workspace(&WorkspaceOptions {
        root: cli.root,
        config: cli.config,
        addons_path: cli.addons_path,
        odoo_src: cli.odoo_src,
    })?;

    match cli.command {
        Commands::Env => {
            let report = build_env_report(&ws);
            print_value(cli.format, &report, render_env_text, None)?;
            Ok(0)
        }
        Commands::Deps {
            module,
            with_universe,
        } => {
            let graph = ModuleGraph::build(&ws);
            let mut report = graph.deps_report(&module)?;
            if !with_universe {
                report.search_universe.clear();
            }
            print_value(cli.format, &report, render_deps_text, None)?;
            Ok(0)
        }
        Commands::Model {
            model,
            module,
            limit,
            include_tests,
            only_local,
            section,
            summary,
        } => {
            let graph = ModuleGraph::build(&ws);
            let mut report = inspect_model(
                &graph,
                &ModelQuery {
                    model: &model,
                    scope_module: module.as_deref(),
                    limit,
                    include_tests,
                    only_local,
                },
            )?;
            apply_model_filter(&mut report, &section, summary);
            print_value(cli.format, &report, render_model_text, None)?;
            Ok(0)
        }
        Commands::Xml { xmlid, module } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_xml_chain(&graph, &xmlid, module.as_deref())?;
            print_value(cli.format, &report, render_xml_text, None)?;
            Ok(if report.found { 0 } else { 1 })
        }
        Commands::Verify { module, target } => {
            let graph = ModuleGraph::build(&ws);
            let report = run_verify(&graph, &module, target.as_deref())?;
            match cli.format {
                OutputFormat::Json => print_json(&verify_to_view(&report))?,
                OutputFormat::JsonCompact => print_json_compact(&verify_to_view(&report))?,
                OutputFormat::Text => println!("{}", render_verify_text(&report)),
                OutputFormat::Sarif => println!("{}", render_verify_sarif(&report)),
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::VerifyRefs { module } => {
            let graph = ModuleGraph::build(&ws);
            let report = verify_refs(&graph, &module)?;
            print_value(
                cli.format,
                &report,
                render_verify_refs_text,
                Some(render_verify_refs_sarif),
            )?;
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::VerifyViews { module } => {
            let graph = ModuleGraph::build(&ws);
            let report = verify_views(&graph, &module)?;
            print_value(
                cli.format,
                &report,
                render_verify_views_text,
                Some(render_verify_views_sarif),
            )?;
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::Field {
            target,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_field(&graph, &target, module.as_deref(), only_local)?;
            print_value(cli.format, &report, render_field_text, None)?;
            Ok(0)
        }
        Commands::Method {
            target,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_method(&graph, &target, module.as_deref(), only_local)?;
            print_value(cli.format, &report, render_method_text, None)?;
            Ok(0)
        }
        Commands::Views {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_model_views(&graph, &model, module.as_deref(), only_local)?;
            print_value(cli.format, &report, render_views_text, None)?;
            Ok(0)
        }
        Commands::Security {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_security(&graph, &model, module.as_deref(), only_local)?;
            print_value(cli.format, &report, render_security_text, None)?;
            Ok(0)
        }
        Commands::Actions {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_actions(&graph, &model, module.as_deref(), only_local)?;
            print_value(cli.format, &report, render_actions_text, None)?;
            Ok(0)
        }
        Commands::Owl {
            module,
            bundle,
            symbol,
            only_local,
            all,
        } => {
            let graph = ModuleGraph::build(&ws);
            let effective_local =
                resolve_inventory_only_local(&graph, module.as_deref(), only_local, all);
            let report = inspect_owl(
                &graph,
                &OwlQuery {
                    scope_module: module.as_deref(),
                    bundle: bundle.as_deref(),
                    symbol: symbol.as_deref(),
                    only_local: effective_local,
                },
            )?;
            print_value(cli.format, &report, render_owl_text, None)?;
            Ok(0)
        }
        Commands::Routes {
            module,
            path,
            only_local,
            all,
        } => {
            let graph = ModuleGraph::build(&ws);
            let effective_local =
                resolve_inventory_only_local(&graph, module.as_deref(), only_local, all);
            let report = inspect_routes(
                &graph,
                &RoutesQuery {
                    scope_module: module.as_deref(),
                    path_prefix: path.as_deref(),
                    only_local: effective_local,
                },
            )?;
            print_value(cli.format, &report, render_routes_text, None)?;
            Ok(0)
        }
        Commands::Automations {
            model,
            module,
            only_local,
            all,
        } => {
            let graph = ModuleGraph::build(&ws);
            let effective_local =
                resolve_inventory_only_local(&graph, module.as_deref(), only_local, all);
            let report = inspect_automations(
                &graph,
                &AutomationsQuery {
                    model: model.as_deref(),
                    scope_module: module.as_deref(),
                    only_local: effective_local,
                },
            )?;
            print_value(cli.format, &report, render_automations_text, None)?;
            Ok(0)
        }
        Commands::CheckCompat { module, target } => {
            let graph = ModuleGraph::build(&ws);
            let report = check_compat(&graph, &module, &target)?;
            match cli.format {
                OutputFormat::Json => print_json(&compat_to_view(&report))?,
                OutputFormat::JsonCompact => print_json_compact(&compat_to_view(&report))?,
                OutputFormat::Text => println!("{}", render_compat_text(&report)),
                OutputFormat::Sarif => println!("{}", render_compat_sarif(&report)),
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::Config {
            module,
            key,
            only_local,
            all,
        } => {
            let graph = ModuleGraph::build(&ws);
            let effective_local =
                resolve_inventory_only_local(&graph, module.as_deref(), only_local, all);
            let report = inspect_config(
                &graph,
                &ConfigQuery {
                    scope_module: module.as_deref(),
                    key_filter: key.as_deref(),
                    only_local: effective_local,
                },
            )?;
            print_value(cli.format, &report, render_config_text, None)?;
            Ok(0)
        }
        Commands::InitOdools => {
            println!("{}", render_odools_toml(&ws));
            Ok(0)
        }
    }
}

fn resolve_inventory_only_local(
    graph: &ModuleGraph,
    scope_module: Option<&str>,
    only_local: bool,
    all: bool,
) -> bool {
    if all {
        false
    } else if only_local {
        true
    } else if scope_module.is_some() {
        false
    } else {
        graph.has_local_modules()
    }
}

fn print_value<T: serde::Serialize>(
    format: OutputFormat,
    value: &T,
    text_fn: fn(&T) -> String,
    sarif_fn: Option<fn(&T) -> String>,
) -> Result<(), String> {
    match format {
        OutputFormat::Json => print_json(value),
        OutputFormat::JsonCompact => print_json_compact(value),
        OutputFormat::Text => {
            println!("{}", text_fn(value));
            Ok(())
        }
        OutputFormat::Sarif => {
            let Some(render) = sarif_fn else {
                return Err(
                    "--format sarif is only supported for verify, verify-refs, verify-views, and check-compat"
                        .to_string(),
                );
            };
            println!("{}", render(value));
            Ok(())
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

fn print_json_compact<T: serde::Serialize>(value: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string(value).map_err(|e| format!("json serialization failed: {e}"))?
    );
    Ok(())
}
