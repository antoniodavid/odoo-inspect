use crate::actions_cmd::{inspect_actions, render_actions_text};
use crate::automations_cmd::{inspect_automations, render_automations_text, AutomationsQuery};
use crate::compat_cmd::{check_compat, render_compat_text};
use crate::config_cmd::{inspect_config, render_config_text, ConfigQuery};
use crate::env_cmd::{build_env_report, render_env_text};
use crate::graph::{render_deps_text, ModuleGraph};
use crate::model_cmd::{inspect_model, render_model_text, ModelQuery};
use crate::owl_cmd::{inspect_owl, render_owl_text, OwlQuery};
use crate::routes_cmd::{inspect_routes, render_routes_text, RoutesQuery};
use crate::security_cmd::{inspect_security, render_security_text};
use crate::symbol_cmd::{inspect_field, inspect_method, render_field_text, render_method_text};
use crate::verify_views_cmd::{render_verify_views_text, verify_views};
use crate::workspace::{resolve_workspace, WorkspaceOptions};
use crate::xml_index::{
    inspect_model_views, inspect_xml_chain, render_verify_refs_text, render_views_text,
    render_xml_text, verify_refs,
};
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
        /// Show only contributions belonging to modules under --root
        #[arg(long)]
        only_local: bool,
    },
    /// Trace full view/QWeb template inheritance tree (ancestors, descendants, xpath, t-call)
    Xml {
        /// XML ID (module.xml_id, or xml_id with --module)
        xmlid: String,
        /// Limit scan to the search universe of this module
        #[arg(long)]
        module: Option<String>,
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
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_model(
                &graph,
                &ModelQuery {
                    model: &model,
                    scope_module: module.as_deref(),
                    limit,
                    include_tests,
                    only_local,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_model_text(&report)),
            }
            Ok(0)
        }
        Commands::Xml { xmlid, module } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_xml_chain(&graph, &xmlid, module.as_deref())?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_xml_text(&report)),
            }
            Ok(if report.found { 0 } else { 1 })
        }
        Commands::VerifyRefs { module } => {
            let graph = ModuleGraph::build(&ws);
            let report = verify_refs(&graph, &module)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_verify_refs_text(&report)),
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::VerifyViews { module } => {
            let graph = ModuleGraph::build(&ws);
            let report = verify_views(&graph, &module)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_verify_views_text(&report)),
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::Field {
            target,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_field(&graph, &target, module.as_deref(), only_local)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_field_text(&report)),
            }
            Ok(0)
        }
        Commands::Method {
            target,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_method(&graph, &target, module.as_deref(), only_local)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_method_text(&report)),
            }
            Ok(0)
        }
        Commands::Views {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_model_views(&graph, &model, module.as_deref(), only_local)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_views_text(&report)),
            }
            Ok(0)
        }
        Commands::Security {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_security(&graph, &model, module.as_deref(), only_local)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_security_text(&report)),
            }
            Ok(0)
        }
        Commands::Actions {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_actions(&graph, &model, module.as_deref(), only_local)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_actions_text(&report)),
            }
            Ok(0)
        }
        Commands::Owl {
            module,
            bundle,
            symbol,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_owl(
                &graph,
                &OwlQuery {
                    scope_module: module.as_deref(),
                    bundle: bundle.as_deref(),
                    symbol: symbol.as_deref(),
                    only_local,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_owl_text(&report)),
            }
            Ok(0)
        }
        Commands::Routes {
            module,
            path,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_routes(
                &graph,
                &RoutesQuery {
                    scope_module: module.as_deref(),
                    path_prefix: path.as_deref(),
                    only_local,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_routes_text(&report)),
            }
            Ok(0)
        }
        Commands::Automations {
            model,
            module,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_automations(
                &graph,
                &AutomationsQuery {
                    model: model.as_deref(),
                    scope_module: module.as_deref(),
                    only_local,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_automations_text(&report)),
            }
            Ok(0)
        }
        Commands::CheckCompat { module, target } => {
            let graph = ModuleGraph::build(&ws);
            let report = check_compat(&graph, &module, &target)?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_compat_text(&report)),
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Commands::Config {
            module,
            key,
            only_local,
        } => {
            let graph = ModuleGraph::build(&ws);
            let report = inspect_config(
                &graph,
                &ConfigQuery {
                    scope_module: module.as_deref(),
                    key_filter: key.as_deref(),
                    only_local,
                },
            )?;
            match cli.format {
                OutputFormat::Json => print_json(&report)?,
                OutputFormat::Text => println!("{}", render_config_text(&report)),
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
