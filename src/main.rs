mod app;
mod filecmp;
mod git;
mod model;
mod parser;
mod rows;
mod ui;

use anyhow::{bail, Result};
use clap::Parser;
use rows::ViewMode;
use std::io::IsTerminal;
use std::path::PathBuf;

const EXAMPLES: &str = "\
Examples:
  comparerr                          unstaged changes (plain `git diff`)
  comparerr --cached                 staged changes
  comparerr HEAD~3                   everything in the last three commits
  comparerr main..feature -- src/    a branch range, limited to one path
  comparerr -s -U10 HEAD~1           side-by-side, 10 lines of context
  comparerr -f old.rs new.rs         compare any two files (git not needed)

All arguments other than comparerr's own flags are passed straight to
`git diff`, so every git diff option works. Use `--` if an argument of
yours collides with a comparerr flag.

Keys: up/down switch file · j/k scroll · space/b page · left/right pan
      g/G top/end · v toggle inline/side-by-side · q quit";

/// A friendlier `git diff` for your terminal.
#[derive(Parser, Debug)]
#[command(name = "comparerr", version, about, after_help = EXAMPLES)]
struct Cli {
    /// Show diffs side-by-side
    #[arg(short = 's', long = "side-by-side")]
    side_by_side: bool,

    /// Show diffs inline / unified (default)
    #[arg(short = 'i', long, conflicts_with = "side_by_side")]
    inline: bool,

    /// Compare two arbitrary files instead of running git diff
    #[arg(short = 'f', long, num_args = 2, value_names = ["OLD", "NEW"])]
    files: Option<Vec<PathBuf>>,

    /// Arguments passed through to `git diff` (revisions, paths, options)
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    git_args: Vec<String>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mode = if cli.side_by_side {
        ViewMode::SideBySide
    } else {
        ViewMode::Inline
    };

    let (files, raw) = if let Some(pair) = &cli.files {
        if !cli.git_args.is_empty() {
            bail!("--files takes exactly two paths and no git diff arguments");
        }
        let (file, raw) = filecmp::diff_files(&pair[0], &pair[1])?;
        if !file.is_binary && file.hunks.is_empty() {
            println!("Files are identical.");
            return Ok(());
        }
        (vec![file], raw)
    } else {
        let raw = git::run_diff(&cli.git_args)?;
        (parser::parse_patch(&raw), raw)
    };

    // Piped or redirected: behave like plain git diff.
    if !std::io::stdout().is_terminal() {
        print!("{raw}");
        return Ok(());
    }

    if files.is_empty() {
        if raw.trim().is_empty() {
            println!("No changes.");
        } else {
            // Non-patch output (--stat, --name-only, ...): pass it through.
            print!("{raw}");
        }
        return Ok(());
    }

    app::run(files, mode)
}
