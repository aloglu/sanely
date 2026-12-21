mod cli;
mod config;
mod output;
mod presets;
mod sane;

use anyhow::{Context, Result, bail};
use clap::Parser;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::cli::{Cli, Command, ConfigAction, ScanArgs};
use crate::config::{AppConfig, config_file_path};
use crate::output::{ScannedPage, resolve_output_path, save_pages};
use crate::presets::{MM_PER_CM, parse_dimensions_cm};
use crate::sane::{
    PrivateWorkspace, ScanRequest, compute_scan_rect, list_devices, query_capabilities,
    resolve_sane_mode, scan_page, validate_dpi,
};

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let cfg = AppConfig::load()?;

    match cli.command {
        Some(Command::Devices { device }) => cmd_devices(device.as_deref()),
        Some(Command::Presets) => cmd_presets(&cfg),
        Some(Command::Config { action }) => cmd_config(&cfg, action),
        None => cmd_scan(&cfg, &cli.scan),
    }
}

fn cmd_devices(specific_device: Option<&str>) -> Result<()> {
    if let Some(dev) = specific_device {
        println!("Scanner: {dev}");
        let caps = query_capabilities(Some(dev))?;
        print_capabilities(&caps);
        return Ok(());
    }

    let devices = list_devices()?;
    if devices.is_empty() {
        println!("No SANE scanners found.");
        println!("Check that your scanner is powered on and connected.");
        return Ok(());
    }

    for dev in &devices {
        println!("Device ID: {}", dev.id);
        println!("  Model:   {} {} ({})", dev.vendor, dev.model, dev.device_type);
        if let Ok(caps) = query_capabilities(Some(&dev.id)) {
            print_capabilities(&caps);
        }
        println!();
    }

    Ok(())
}

fn print_capabilities(caps: &sane::ScannerCapabilities) {
    if let (Some(w), Some(h)) = (caps.bed_width_mm, caps.bed_height_mm) {
        println!(
            "  Glass:   {:.1} x {:.1} cm ({:.1} x {:.1} mm)",
            w / MM_PER_CM,
            h / MM_PER_CM,
            w,
            h
        );
    }
    if !caps.modes.is_empty() {
        println!("  Modes:   {}", caps.modes.join(", "));
    }
    match &caps.resolutions {
        sane::ResolutionSpec::Discrete(vals) => {
            let list: Vec<String> = vals.iter().map(ToString::to_string).collect();
            println!("  DPI:     {}", list.join(", "));
        }
        sane::ResolutionSpec::Range { min, max, step } => {
            if let Some(s) = step {
                println!("  DPI:     {min}..{max} (step {s})");
            } else {
                println!("  DPI:     {min}..{max}");
            }
        }
        sane::ResolutionSpec::Unknown => {}
    }
    if !caps.sources.is_empty() {
        println!("  Sources: {}", caps.sources.join(", "));
    }
}

fn cmd_presets(cfg: &AppConfig) -> Result<()> {
    let presets = cfg.all_presets()?;
    println!(
        "{:<12} {:<16} {:<6} {:<7} {:<6} {}",
        "PRESET", "SIZE (cm)", "DPI", "MODE", "FORMAT", "DESCRIPTION"
    );
    println!("{}", "-".repeat(78));
    for preset in presets.values() {
        let size = format!(
            "{:.1}x{:.1}",
            preset.width_mm / MM_PER_CM,
            preset.height_mm / MM_PER_CM
        );
        println!(
            "{:<12} {:<16} {:<6} {:<7} {:<6} {}",
            preset.name,
            size,
            preset.dpi,
            preset.color_mode.as_str(),
            preset.format.as_str(),
            preset.description
        );
    }
    Ok(())
}

fn cmd_config(cfg: &AppConfig, action: ConfigAction) -> Result<()> {
    match action {
        ConfigAction::Init { force } => {
            let path = AppConfig::write_default_file(force)?;
            println!("Created settings file at {}", path.display());
        }
        ConfigAction::Path => {
            let path = config_file_path()?;
            println!("{}", path.display());
        }
        ConfigAction::Show => {
            let path = config_file_path()?;
            println!("Settings file: {}", path.display());
            println!(
                "Default device: {}",
                cfg.default_device.as_deref().unwrap_or("(auto-detect)")
            );
            println!("Alignment corner: {}", cfg.alignment_corner.as_str());
            println!("Output folder: {}", cfg.resolve_output_dir().display());
            println!("Safety margin: {:.1} mm", cfg.safety_margin_mm);
            println!("Custom presets: {}", cfg.presets.len());
        }
    }
    Ok(())
}

fn cmd_scan(cfg: &AppConfig, args: &ScanArgs) -> Result<()> {
    let Some(preset_arg) = &args.preset else {
        bail!("Missing preset name. Run `sanely presets` to list presets or `sanely --help` for usage.");
    };

    let all_presets = cfg.all_presets()?;
    let key = preset_arg.trim().to_ascii_lowercase();
    let preset = all_presets.get(&key).with_context(|| {
        let names: Vec<&str> = all_presets.keys().map(String::as_str).collect();
        format!(
            "Unknown preset '{}'. Available presets: {}.",
            preset_arg,
            names.join(", ")
        )
    })?;

    let (width_mm, height_mm) = match &args.size {
        Some(raw) => parse_dimensions_cm(raw)?,
        None => (preset.width_mm, preset.height_mm),
    };
    let dpi = args.dpi.unwrap_or(preset.dpi);
    let color_mode = args.resolved_color_mode().unwrap_or(preset.color_mode);
    let corner = args.corner.map(Into::into).unwrap_or(cfg.alignment_corner);
    let format = args.format.map(Into::into).unwrap_or(preset.format);
    let device = args.device.clone().or_else(|| cfg.default_device.clone());
    let save_dir = args
        .save
        .clone()
        .unwrap_or_else(|| cfg.resolve_output_dir());

    if args.dry_run {
        let caps = query_capabilities(device.as_deref()).ok();
        let (bed_w, bed_h) = caps
            .as_ref()
            .map(|c| (c.bed_width_mm, c.bed_height_mm))
            .unwrap_or((None, None));
        let rect = compute_scan_rect(width_mm, height_mm, cfg.safety_margin_mm, corner, bed_w, bed_h)?;
        let out_path = resolve_output_path(args.output.as_deref(), &save_dir, &preset.name, format)?;

        println!("Dry run (no scan executed):");
        println!("  Preset:  {}", preset.name);
        println!(
            "  Device:  {}",
            device.as_deref().unwrap_or("(auto-detect)")
        );
        println!(
            "  Scanner: {}",
            if caps.is_some() {
                "connected (limits verified via SANE)"
            } else {
                "not connected (using preset geometry)"
            }
        );
        println!(
            "  Area:    left={:.1} mm, top={:.1} mm, width={:.1} mm, height={:.1} mm ({})",
            rect.left,
            rect.top,
            rect.width,
            rect.height,
            corner.as_str()
        );
        println!("  Quality: {} DPI, {} mode", dpi, color_mode.as_str());
        println!("  Format:  {}", format.as_str());
        println!("  Output:  {}", out_path.display());
        return Ok(());
    }

    let caps = query_capabilities(device.as_deref())?;
    validate_dpi(dpi, &caps.resolutions)?;
    let sane_mode = resolve_sane_mode(color_mode, &caps.modes)?;
    let rect = compute_scan_rect(
        width_mm,
        height_mm,
        cfg.safety_margin_mm,
        corner,
        caps.bed_width_mm,
        caps.bed_height_mm,
    )?;

    let req = ScanRequest {
        device,
        mode: sane_mode,
        dpi,
        source: args.source.clone(),
        rect,
    };

    let workspace = PrivateWorkspace::new()?;
    let mut pages: Vec<ScannedPage> = Vec::new();
    let mut raw_paths = Vec::new();

    if args.multi {
        let mut page_num = 1usize;
        loop {
            println!("Scanning page {page_num}...");
            let bytes = scan_page(&req)?;
            let raw_path = workspace.write_private_file(&format!("page-{page_num:02}.png"), &bytes)?;
            let img = image::load_from_memory(&bytes)
                .context("Failed to decode scanned PNG image from SANE.")?;
            pages.push(ScannedPage { image: img, dpi });
            raw_paths.push(raw_path);

            if !prompt_continue("Press Enter to scan the next page, or type 'q' then Enter to finish: ")? {
                break;
            }
            page_num += 1;
        }
    } else {
        let total = args.pages.unwrap_or(1);
        if total == 0 {
            bail!("Page count must be at least 1.");
        }
        for page_num in 1..=total {
            if page_num > 1 {
                prompt_enter(&format!("Place page {page_num} on the scanner, then press Enter: "))?;
            }
            println!("Scanning page {page_num} of {total}...");
            let bytes = scan_page(&req)?;
            let raw_path = workspace.write_private_file(&format!("page-{page_num:02}.png"), &bytes)?;
            let img = image::load_from_memory(&bytes)
                .context("Failed to decode scanned PNG image from SANE.")?;
            pages.push(ScannedPage { image: img, dpi });
            raw_paths.push(raw_path);
        }
    }

    let dest = resolve_output_path(args.output.as_deref(), &save_dir, &preset.name, format)?;
    let written = save_pages(&pages, format, &dest)?;

    if args.keep_raw {
        copy_raw_files(&raw_paths, &dest)?;
    }

    for path in &written {
        println!("Saved: {}", path.display());
    }

    Ok(())
}

fn copy_raw_files(raw_paths: &[std::path::PathBuf], dest: &Path) -> Result<()> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("scan");
    for (idx, raw) in raw_paths.iter().enumerate() {
        let target = parent.join(format!("{stem}-raw-{:02}.png", idx + 1));
        fs::copy(raw, &target)
            .with_context(|| format!("Failed to save raw scan to {}", target.display()))?;
        println!("Saved raw: {}", target.display());
    }
    Ok(())
}

fn prompt_enter(message: &str) -> Result<()> {
    print!("{message}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(())
}

fn prompt_continue(message: &str) -> Result<bool> {
    print!("{message}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let trimmed = line.trim().to_ascii_lowercase();
    Ok(trimmed != "q" && trimmed != "quit" && trimmed != "n" && trimmed != "no")
}
