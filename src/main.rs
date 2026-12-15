mod cli;
mod config;
mod constants;
mod doctor;
mod engine;
mod history;
mod theme;
mod tui;
mod update;

use clap::Parser;

use crate::cli::{
    render_man_page, resolve_cli_format, run_cli_check_update, run_cli_history, run_cli_test,
    CliArgs, OutputFormat,
};
use crate::config::{load_config, resolve_settings, CliOverrides};
use crate::constants::{set_unicode, size_preset_for_mb};
use crate::doctor::run_doctor;
use crate::tui::run_tui;
use crate::update::UPDATE_INTERVAL_ENV;

#[cfg(test)]
mod tests;

fn main() {
    let args = CliArgs::parse();

    if args.man {
        print!("{}", render_man_page());
        std::process::exit(0);
    }

    let (config, config_issues) = load_config(None);
    for issue in &config_issues {
        eprintln!("blip: config: {issue}");
    }
    if let Some(ref interval) = config.update_interval {
        if std::env::var_os(UPDATE_INTERVAL_ENV).is_none() {
            std::env::set_var(UPDATE_INTERVAL_ENV, interval);
        }
    }

    let overrides = CliOverrides {
        size: args.size,
        db: args.db.clone(),
        privacy: if args.privacy {
            Some(true)
        } else if args.no_privacy {
            Some(false)
        } else {
            None
        },
        no_color: if args.no_color {
            Some(true)
        } else if args.color {
            Some(false)
        } else {
            None
        },
        unicode: if args.unicode {
            Some(true)
        } else if args.no_unicode {
            Some(false)
        } else {
            None
        },
        theme: args.theme.clone(),
    };

    let settings = resolve_settings(&overrides, &config);
    set_unicode(settings.unicode);

    let preset_idx = size_preset_for_mb(settings.size);

    let as_json = args.json || args.format == Some(OutputFormat::Json);

    if args.doctor {
        let code = run_doctor(
            &settings.db,
            &config,
            &config_issues,
            args.offline,
            as_json,
            settings.no_color,
        );
        std::process::exit(code);
    }

    if args.check_update || args.copy {
        let code = run_cli_check_update(as_json, settings.no_color, &settings.theme, args.copy);
        std::process::exit(code);
    }

    if let Some(limit) = args.history {
        let code = run_cli_history(
            limit,
            settings.privacy,
            &settings.db,
            as_json,
            settings.no_color,
            &settings.theme,
        );
        std::process::exit(code);
    }

    if args.cli || args.simple || args.csv || args.json || args.format.is_some() {
        let format = resolve_cli_format(&args);
        let code = run_cli_test(
            preset_idx,
            settings.privacy,
            !args.no_save,
            &settings.db,
            format,
            settings.no_color,
            &settings.theme,
            !args.no_update_check,
        );
        std::process::exit(code);
    }

    match run_tui(
        settings.db,
        preset_idx,
        settings.privacy,
        settings.no_color,
        settings.theme,
        !args.no_update_check,
    ) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("blip: TUI error: {e}");
            std::process::exit(1);
        }
    }
}
