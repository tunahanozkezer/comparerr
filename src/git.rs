//! Thin wrapper around the `git diff` command.

use anyhow::{bail, Context, Result};
use std::process::Command;

/// Run `git diff` with the user's arguments passed through verbatim and
/// return its stdout. Color and external diff drivers are disabled so the
/// output stays machine-parseable; everything else is up to the caller's args.
pub fn run_diff(args: &[String]) -> Result<String> {
    let output = Command::new("git")
        .args([
            "-c",
            "core.quotepath=false",
            "-c",
            "color.ui=never",
            "diff",
            "--no-color",
            "--no-ext-diff",
        ])
        .args(args)
        .output()
        .context("failed to run git — is it installed and on your PATH?")?;

    // git diff exits 1 when differences exist under --exit-code/--no-index;
    // only treat >1 (or signal death) as an actual error.
    let code = output.status.code().unwrap_or(-1);
    if code != 0 && code != 1 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("git diff failed:\n{}", stderr.trim());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
