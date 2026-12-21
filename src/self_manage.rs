use anyhow::{Context, Result, bail};
use directories::ProjectDirs;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use crate::sane::PrivateWorkspace;
use crate::ui;

pub const DEFAULT_REPO_SLUG: &str = "aloglu/sanely";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

fn repo_slug() -> Result<String> {
    let raw = env::var("SANELY_REPO")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REPO_SLUG.to_string());
    validate_repo_slug(&raw)
}

pub fn validate_repo_slug(slug: &str) -> Result<String> {
    let trimmed = slug.trim();
    let Some((owner, repo)) = trimmed.split_once('/') else {
        bail!("Invalid SANELY_REPO '{slug}'. Use 'owner/repo' format.");
    };
    let valid_part = |p: &str| {
        !p.is_empty()
            && !p.contains("..")
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    };
    if !valid_part(owner) || !valid_part(repo) || repo.contains('/') {
        bail!("Invalid SANELY_REPO '{slug}'. Use 'owner/repo' format.");
    }
    Ok(trimmed.to_string())
}

fn release_asset_name() -> Result<&'static str> {
    match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => Ok("sanely-linux-x86_64"),
        ("linux", "aarch64") => Ok("sanely-linux-aarch64"),
        (os, arch) => bail!(
            "No prebuilt binary is available for {os}/{arch}. Build from source with `cargo install --path .`."
        ),
    }
}

/// Checks GitHub Releases for a newer version, verifies SHA-256, and replaces the binary atomically.
pub fn run_update(check_only: bool) -> Result<()> {
    let repo = repo_slug()?;
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");

    let resp = ui::with_spinner(&format!("Checking for updates ({repo})..."), || {
        Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                "User-Agent: sanely-updater",
            ])
            .arg(&api_url)
            .output()
            .map_err(|err| {
                if err.kind() == ErrorKind::NotFound {
                    anyhow::anyhow!("`curl` is required to check for updates.")
                } else {
                    anyhow::anyhow!("Failed to run `curl`: {err}")
                }
            })
    })?;

    if !resp.status.success() {
        let stderr = String::from_utf8_lossy(&resp.stderr);
        bail!(
            "Could not check latest release for {repo}. Has a release been published yet? Details: {}",
            stderr.trim()
        );
    }

    let body = String::from_utf8_lossy(&resp.stdout);
    let latest_tag = extract_tag_name(&body)
        .context("Could not find a release version in the GitHub response.")?;
    let latest_clean = latest_tag.trim_start_matches('v');

    if !is_newer_version(CURRENT_VERSION, latest_clean) {
        ui::print_success(&format!("sanely v{CURRENT_VERSION} is already up to date."));
        return Ok(());
    }

    ui::print_note(&format!(
        "New version available: v{latest_clean} (current: v{CURRENT_VERSION})."
    ));
    if check_only {
        println!("Run {} to install it.", ui::command("sanely update"));
        return Ok(());
    }

    let asset = release_asset_name()?;
    let workspace = PrivateWorkspace::new()?;
    let bin_path = workspace.path().join(asset);
    let sums_path = workspace.path().join("SHA256SUMS");

    let base_dl = format!("https://github.com/{repo}/releases/download/{latest_tag}");
    ui::with_spinner(&format!("Downloading sanely v{latest_clean}..."), || {
        download_https(&format!("{base_dl}/{asset}"), &bin_path)?;
        download_https(&format!("{base_dl}/SHA256SUMS"), &sums_path)?;
        verify_sha256(&sums_path, asset, workspace.path())
    })?;

    #[cfg(unix)]
    {
        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755))
            .context("Failed to mark downloaded binary as executable.")?;
    }

    let current_exe = env::current_exe().context("Could not locate the running sanely binary.")?;
    let parent = current_exe
        .parent()
        .context("Could not determine install folder.")?;
    let staged = parent.join(".sanely.new");

    fs::copy(&bin_path, &staged).with_context(|| {
        format!(
            "Could not write to {}. If sanely is installed in a system folder, update with appropriate permissions.",
            parent.display()
        )
    })?;
    #[cfg(unix)]
    {
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&staged, &current_exe).with_context(|| {
        let _ = fs::remove_file(&staged);
        format!("Failed to replace {}", current_exe.display())
    })?;

    ui::print_success(&format!(
        "Updated sanely to v{latest_clean} at {}.",
        current_exe.display()
    ));
    Ok(())
}

fn download_https(url: &str, dest: &std::path::Path) -> Result<()> {
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--output",
        ])
        .arg(dest)
        .arg(url)
        .output()
        .context("Failed to execute `curl`.")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("Download failed ({url}): {}", stderr.trim());
    }
    Ok(())
}

fn verify_sha256(sums_path: &std::path::Path, asset: &str, workdir: &std::path::Path) -> Result<()> {
    let contents = fs::read_to_string(sums_path).context("Failed to read SHA256SUMS.")?;
    let expected_line = contents
        .lines()
        .find(|line| line.split_whitespace().last() == Some(asset))
        .with_context(|| format!("Checksum for '{asset}' not found in SHA256SUMS."))?;

    let single_sum = workdir.join("expected.sha256");
    fs::write(&single_sum, format!("{expected_line}\n"))?;

    let status = Command::new("sha256sum")
        .args(["--check", "--status"])
        .arg(&single_sum)
        .current_dir(workdir)
        .status()
        .context("Failed to run `sha256sum` to verify the download.")?;

    if !status.success() {
        bail!("Checksum verification failed for '{asset}'. Aborting update.");
    }
    Ok(())
}

/// Uninstalls the sanely binary and optionally removes settings and OCR data (`--purge`).
pub fn run_uninstall(purge: bool, assume_yes: bool) -> Result<()> {
    let current_exe = env::current_exe().context("Could not locate the running sanely binary.")?;
    let mut existing_dirs: Vec<PathBuf> = Vec::new();

    if let Some(proj) = ProjectDirs::from("", "", "sanely") {
        let cfg_dir = proj.config_dir().to_path_buf();
        if cfg_dir.exists() {
            existing_dirs.push(cfg_dir);
        }
        let data_dir = proj.data_dir().to_path_buf();
        if data_dir.exists() {
            existing_dirs.push(data_dir);
        }
    }

    let mut remove_data = purge;

    if !assume_yes {
        let mut to_remove = vec![current_exe.display().to_string()];
        if remove_data {
            for dir in &existing_dirs {
                to_remove.push(dir.display().to_string());
            }
        }
        let heading = if to_remove.len() == 1 {
            "Binary to remove"
        } else {
            "Files to remove"
        };
        ui::print_list_section(heading, &to_remove);
        println!();
        if !ui::confirm_yes_no("Confirm uninstall?")? {
            println!();
            ui::print_note("Uninstall cancelled.");
            return Ok(());
        }

        if !remove_data && !existing_dirs.is_empty() {
            println!();
            let dir_paths: Vec<String> = existing_dirs
                .iter()
                .map(|d| d.display().to_string())
                .collect();
            ui::print_list_section("Settings and OCR data", &dir_paths);
            println!();
            remove_data = ui::confirm_yes_no("Also remove these folders?")?;
        }
    }

    if remove_data {
        for dir in &existing_dirs {
            fs::remove_dir_all(dir)
                .with_context(|| format!("Failed to remove {}", dir.display()))?;
        }
    }

    fs::remove_file(&current_exe)
        .with_context(|| format!("Failed to remove binary {}", current_exe.display()))?;

    println!();
    ui::print_success("sanely has been uninstalled.");
    if !remove_data && !existing_dirs.is_empty() {
        let kept_paths: Vec<String> = existing_dirs
            .iter()
            .map(|d| d.display().to_string())
            .collect();
        println!();
        ui::print_list_section("Kept folders", &kept_paths);
    }
    Ok(())
}

pub fn extract_tag_name(json: &str) -> Option<String> {
    let key = "\"tag_name\"";
    let idx = json.find(key)?;
    let after_key = &json[idx + key.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    let rest = after_colon.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32) {
        let mut parts = s.trim_start_matches('v').split('.');
        let major = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let patch = parts
            .next()
            .and_then(|v| v.split('-').next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        (major, minor, patch)
    };
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_tag_name_from_github_json() {
        let sample = r#"{"url":"https://api.github.com/...","tag_name": "v0.2.1","draft":false}"#;
        assert_eq!(extract_tag_name(sample), Some("v0.2.1".to_string()));
    }

    #[test]
    fn validates_repo_slug_format() {
        assert_eq!(validate_repo_slug("aloglu/sanely").unwrap(), "aloglu/sanely");
        assert!(validate_repo_slug("not-a-repo").is_err());
        assert!(validate_repo_slug("a/b/c").is_err());
        assert!(validate_repo_slug("../evil/repo").is_err());
    }

    #[test]
    fn compares_semantic_versions() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }
}
