//! `state update`: the latest release in place of this one, then `state up` with it. The install script
//! (web/install.sh, built in) does the download and checks it against the release's checksums.

use crate::daemon::{self, exe, Found};
use crate::usage::fail;
use std::path::Path;
use std::process::Command;

const LATEST: &str = "https://github.com/one-state/state/releases/latest";

pub fn run(args: &[String]) {
    // (asked first: once the file is replaced, Linux calls this one "deleted")
    let me = exe();
    let file = std::fs::canonicalize(&me).unwrap_or_else(|_| me.clone());
    let dir = file.parent().unwrap_or(Path::new("."));
    if built_here(dir) {
        fail(format!("This State was built from source ({}). Nothing was changed.\nBuild it again there: git pull && cargo build --release", file.display()))
    }
    let mine = env!("CARGO_PKG_VERSION");
    let asked = std::env::var("STATE_VERSION").ok().filter(|v| !v.is_empty());
    let version = asked.clone().unwrap_or_else(|| latest().unwrap_or_else(|e| fail(format!("{e}. Nothing was changed."))));
    let install = asked.is_some() || number(&version) > number(mine);
    if install {
        println!("State {mine} → {}", version.trim_start_matches('v'));
        let done = Command::new("sh").args(["-c", crate::cloud_api::INSTALL]).env("STATE_VERSION", &version).env("STATE_BIN", dir).env("STATE_UPDATE", "1").status();
        if !done.is_ok_and(|s| s.success()) {
            fail("The update stopped (see above). State goes on as it was.")
        }
    } else {
        println!("State {mine} is the latest release.");
    }
    let daemon = match daemon::find().0 {
        Found::State(h) if h.mine() => h,
        _ => return println!("State does not run now. Start it: state up"),
    };
    // (the install script may have been run by hand, without `state up` after it)
    if !install && daemon.this_build() {
        return;
    }
    let mut up = Command::new(&me);
    up.arg("up").args(args);
    if daemon.without_service() {
        up.arg("--no-service");
    }
    println!();
    match up.status() {
        Ok(s) => std::process::exit(s.code().unwrap_or(1)),
        Err(e) => fail(format!("State is updated, but {} does not start: {e}", me.display())),
    }
}

/// In cargo's own folder: a download there would be lost at the next build.
fn built_here(dir: &Path) -> bool {
    dir.ancestors().take(3).any(|d| d.file_name().is_some_and(|n| n == "target") && d.join("CACHEDIR.TAG").exists())
}

/// The tag of the latest release: where GitHub's "latest" page leads.
fn latest() -> Result<String, String> {
    let out = Command::new("curl").args(["-fsSLI", "--max-time", "20", "-o", "/dev/null", "-w", "%{url_effective}", LATEST]).output().map_err(|e| format!("It needs curl to ask GitHub for the latest release: {e}"))?;
    let page = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let tag = page.rsplit_once("/tag/").map(|(_, t)| t.to_string()).filter(|t| out.status.success() && number(t).is_some());
    tag.ok_or_else(|| format!("GitHub did not say which release is the latest ({LATEST}): {}", String::from_utf8_lossy(&out.stderr).trim()))
}

fn number(version: &str) -> Option<(u32, u32, u32)> {
    let mut n = version.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions_compare_as_numbers() {
        let n = super::number;
        assert!(n("v0.10.0") > n("0.9.3") && n("v0.7.0") == n("0.7.0") && n("nightly").is_none());
    }
}
