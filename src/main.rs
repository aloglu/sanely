mod cli;
mod config;
mod input;
mod ocr;
mod output;
mod presets;
mod sane;
mod self_manage;
mod vision;

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::DynamicImage;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::cli::{Cli, Command, ConfigAction, OcrAction, PresetAction, PresetModifyArgs, ScanArgs};
use crate::config::{
    AlignmentCorner, AppConfig, CustomPresetConfig, config_file_path, default_documents_dir,
    validate_preset_name,
};
use crate::output::{ScannedPage, resolve_output_path, save_pages};
use crate::presets::{
    ColorMode, DEFAULT_DOC_DPI, MM_PER_CM, OutputFormat, Preset, WorkflowKind, parse_dimensions_cm,
    standard_sizes_mm,
};
use crate::sane::{
    PrivateWorkspace, ScanRectMm, ScanRequest, compute_scan_rect, list_devices, query_capabilities,
    resolve_sane_mode, scan_page, validate_dpi,
};
use crate::vision::{
    DetectionOutcome, apply_rounded_corners, compose_id_front_and_back, detect_and_crop,
};

/// Default safety margin (mm) used when scanning a specific corner with auto-crop enabled.
const CORNER_AUTO_CROP_MARGIN_MM: f64 = 8.0;

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = AppConfig::load()?;

    match cli.command {
        Some(Command::Devices { device }) => cmd_devices(device.as_deref()),
        Some(Command::Preset { action }) => cmd_preset(&mut cfg, action),
        Some(Command::Presets) => cmd_preset_list(&cfg),
        Some(Command::Config { action }) => cmd_config(&mut cfg, action),
        Some(Command::Ocr { action }) => cmd_ocr(action),
        Some(Command::Update { check }) => self_manage::run_update(check),
        Some(Command::Uninstall { purge, yes }) => self_manage::run_uninstall(purge, yes),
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

fn cmd_preset(cfg: &mut AppConfig, action: PresetAction) -> Result<()> {
    match action {
        PresetAction::List => cmd_preset_list(cfg),
        PresetAction::Show { name } => cmd_preset_show(cfg, &name),
        PresetAction::Create { name, opts } => cmd_preset_create(cfg, &name, &opts),
        PresetAction::Edit { name, opts } => cmd_preset_edit(cfg, &name, &opts),
        PresetAction::Delete { name } => {
            cfg.delete_preset(&name)?;
            cfg.save()?;
            println!("Deleted preset '{}'.", name.trim().to_ascii_lowercase());
            Ok(())
        }
        PresetAction::Reset { name } => {
            cfg.reset_presets(name.as_deref())?;
            cfg.save()?;
            match name {
                Some(n) => println!("Reset preset '{}' to default.", n.trim().to_ascii_lowercase()),
                None => println!("Reset all built-in presets to defaults."),
            }
            Ok(())
        }
    }
}

fn cmd_preset_list(cfg: &AppConfig) -> Result<()> {
    let presets = cfg.all_presets()?;
    if presets.is_empty() {
        println!("No presets found. Run `sanely preset reset` or `sanely preset create`.");
        return Ok(());
    }
    println!(
        "{:<10} {:<12} {:<5} {:<6} {:<6} {:<6} {}",
        "PRESET", "SIZE (cm)", "DPI", "MODE", "FORMAT", "CROP", "DESCRIPTION"
    );
    println!("{}", "-".repeat(84));
    for preset in presets.values() {
        let size = format!(
            "{:.1}x{:.1}",
            preset.width_mm / MM_PER_CM,
            preset.height_mm / MM_PER_CM
        );
        println!(
            "{:<10} {:<12} {:<5} {:<6} {:<6} {:<6} {}",
            preset.name,
            size,
            preset.dpi,
            preset.color_mode.as_str(),
            preset.format.as_str(),
            if preset.auto_crop { "auto" } else { "fixed" },
            preset.description
        );
    }
    Ok(())
}

fn cmd_preset_show(cfg: &AppConfig, raw_name: &str) -> Result<()> {
    let all = cfg.all_presets()?;
    let key = raw_name.trim().to_ascii_lowercase();
    let p = all
        .get(&key)
        .with_context(|| format!("Unknown preset '{raw_name}'."))?;

    println!("Preset:          {}", p.name);
    println!("Description:     {}", p.description);
    println!(
        "Size:            {:.1} x {:.1} cm",
        p.width_mm / MM_PER_CM,
        p.height_mm / MM_PER_CM
    );
    println!("DPI:             {}", p.dpi);
    println!("Color mode:      {}", p.color_mode.as_str());
    println!("Format:          {}", p.format.as_str());
    println!("Auto-crop:       {}", if p.auto_crop { "on" } else { "off" });
    println!(
        "Rounded corners: {}",
        if p.round_corners_mm > 0.0 {
            format!("{:.2} mm", p.round_corners_mm)
        } else {
            "off".to_string()
        }
    );
    println!("Page margin:     {:.1} mm", p.margin_mm);
    println!("Rotate:          {} degrees", p.rotate_deg);
    println!(
        "OCR:             {}",
        if p.ocr {
            match &p.ocr_lang {
                Some(l) => format!("on ({l})"),
                None => format!("on ({})", cfg.ocr_lang),
            }
        } else {
            "off".to_string()
        }
    );
    if p.workflow == WorkflowKind::IdCard {
        println!(
            "ID sides:        {}",
            if p.single_sided {
                "single-sided"
            } else if p.separate_pages {
                "front & back (2 pages)"
            } else {
                "front & back (1 combined page)"
            }
        );
    }
    Ok(())
}

fn cmd_preset_create(cfg: &mut AppConfig, raw_name: &str, opts: &PresetModifyArgs) -> Result<()> {
    let name = validate_preset_name(raw_name)?;
    let existing = cfg.all_presets()?;
    if existing.contains_key(&name) {
        bail!("Preset '{name}' already exists. Use `sanely preset edit {name}` to change it.");
    }

    let (width_mm, height_mm) = match &opts.size {
        Some(s) => parse_dimensions_cm(s)?,
        None => (standard_sizes_mm::A4_WIDTH, standard_sizes_mm::A4_HEIGHT),
    };
    let workflow = opts.workflow.map(Into::into).unwrap_or(WorkflowKind::Document);
    let mut preset = Preset {
        name: name.clone(),
        description: opts.description.clone().unwrap_or_else(|| {
            format!(
                "Custom preset ({:.1} x {:.1} cm)",
                width_mm / MM_PER_CM,
                height_mm / MM_PER_CM
            )
        }),
        width_mm,
        height_mm,
        dpi: opts.dpi.unwrap_or(DEFAULT_DOC_DPI),
        color_mode: opts.resolved_color_mode().unwrap_or(ColorMode::Color),
        format: opts.format.map(Into::into).unwrap_or(OutputFormat::Pdf),
        workflow,
        auto_crop: !matches!(workflow, WorkflowKind::Document),
        round_corners_mm: 0.0,
        margin_mm: 0.0,
        rotate_deg: 0,
        ocr: false,
        ocr_lang: None,
        single_sided: false,
        separate_pages: false,
    };

    apply_preset_modifications(&mut preset, opts)?;
    cfg.deleted_builtins.remove(&name);
    cfg.presets.insert(name.clone(), CustomPresetConfig::from(&preset));
    cfg.save()?;
    println!("Created preset '{name}'.");
    Ok(())
}

fn cmd_preset_edit(cfg: &mut AppConfig, raw_name: &str, opts: &PresetModifyArgs) -> Result<()> {
    let key = raw_name.trim().to_ascii_lowercase();
    let existing = cfg.all_presets()?;
    let mut preset = existing
        .get(&key)
        .cloned()
        .with_context(|| format!("Preset '{raw_name}' does not exist. Use `sanely preset create {key}` first."))?;

    apply_preset_modifications(&mut preset, opts)?;
    cfg.deleted_builtins.remove(&key);
    cfg.presets.insert(key.clone(), CustomPresetConfig::from(&preset));
    cfg.save()?;
    println!("Updated preset '{key}'.");
    Ok(())
}

fn apply_preset_modifications(preset: &mut Preset, opts: &PresetModifyArgs) -> Result<()> {
    if let Some(desc) = &opts.description {
        preset.description = desc.clone();
    }
    if let Some(size_str) = &opts.size {
        let (w, h) = parse_dimensions_cm(size_str)?;
        preset.width_mm = w;
        preset.height_mm = h;
    }
    if let Some(dpi) = opts.dpi {
        if dpi == 0 {
            bail!("DPI must be positive.");
        }
        preset.dpi = dpi;
    }
    if let Some(mode) = opts.resolved_color_mode() {
        preset.color_mode = mode;
    }
    if let Some(fmt) = opts.format {
        preset.format = fmt.into();
    }
    if let Some(wf) = opts.workflow {
        preset.workflow = wf.into();
    }
    if opts.auto_crop {
        preset.auto_crop = true;
    } else if opts.no_crop {
        preset.auto_crop = false;
    }
    if opts.no_round_corners {
        preset.round_corners_mm = 0.0;
    } else if let Some(rc) = opts.round_corners {
        preset.round_corners_mm = rc.unwrap_or(standard_sizes_mm::ID1_CORNER_RADIUS);
    }
    if let Some(margin) = opts.margin {
        if !margin.is_finite() || margin < 0.0 {
            bail!("Margin must be zero or positive.");
        }
        preset.margin_mm = margin;
    }
    if let Some(deg) = opts.rotate {
        preset.rotate_deg = deg;
    }
    if opts.no_ocr {
        preset.ocr = false;
        preset.ocr_lang = None;
    } else {
        if opts.ocr || opts.ocr_lang.is_some() {
            preset.ocr = true;
        }
        if let Some(lang) = &opts.ocr_lang {
            preset.ocr_lang = Some(lang.clone());
        }
    }
    if opts.single_sided {
        preset.single_sided = true;
    } else if opts.double_sided {
        preset.single_sided = false;
    }
    if opts.separate_pages {
        preset.separate_pages = true;
    } else if opts.combined_page {
        preset.separate_pages = false;
    }
    Ok(())
}

fn cmd_config(cfg: &mut AppConfig, action: ConfigAction) -> Result<()> {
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
            println!("folder:        {}", cfg.resolve_output_dir().display());
            println!(
                "scanner:       {}",
                cfg.default_device.as_deref().unwrap_or("(auto-detect)")
            );
            println!("corner:        {}", cfg.alignment_corner.as_str());
            println!("language:      {}", cfg.ocr_lang);
        }
        ConfigAction::Set { key, value } => {
            match key.trim().to_ascii_lowercase().as_str() {
                "folder" | "output-dir" | "save" => {
                    cfg.output_dir = Some(PathBuf::from(&value));
                    cfg.save()?;
                    println!("Saved default folder: {value}");
                }
                "scanner" | "device" => {
                    cfg.default_device = Some(value.clone());
                    cfg.save()?;
                    println!("Saved default scanner: {value}");
                }
                "corner" => {
                    let corner = AlignmentCorner::parse(&value)?;
                    cfg.alignment_corner = corner;
                    cfg.save()?;
                    println!("Saved default corner: {}", corner.as_str());
                }
                "language" | "lang" | "ocr-lang" => {
                    for part in value.split('+') {
                        ocr::validate_lang_code(part)?;
                    }
                    cfg.ocr_lang = value.clone();
                    cfg.save()?;
                    println!("Saved default OCR language: {value}");
                }
                _ => bail!(
                    "Unknown setting '{key}'. Available settings: folder, scanner, corner, language."
                ),
            }
        }
        ConfigAction::Unset { key } => {
            match key.trim().to_ascii_lowercase().as_str() {
                "folder" | "output-dir" | "save" => {
                    cfg.output_dir = default_documents_dir();
                    cfg.save()?;
                    println!("Reset folder to default.");
                }
                "scanner" | "device" => {
                    cfg.default_device = None;
                    cfg.save()?;
                    println!("Reset scanner to auto-detect.");
                }
                "corner" => {
                    cfg.alignment_corner = AlignmentCorner::TopLeft;
                    cfg.save()?;
                    println!("Reset corner to top-left.");
                }
                "language" | "lang" | "ocr-lang" => {
                    cfg.ocr_lang = "eng".to_string();
                    cfg.save()?;
                    println!("Reset OCR language to eng.");
                }
                _ => bail!(
                    "Unknown setting '{key}'. Available settings: folder, scanner, corner, language."
                ),
            }
        }
    }
    Ok(())
}

fn cmd_ocr(action: OcrAction) -> Result<()> {
    match action {
        OcrAction::List => {
            let langs = ocr::list_languages()?;
            if langs.is_empty() {
                println!("No OCR languages installed.");
                println!("Install one with: sanely ocr install eng");
            } else {
                println!("Installed OCR languages: {}", langs.join(", "));
            }
            if let Some(dir) = ocr::active_tessdata_dir() {
                println!("Active OCR data folder: {}", dir.display());
            }
        }
        OcrAction::Install { lang } => {
            let path = ocr::install_language(&lang)?;
            println!("Installed OCR language '{lang}' to {}", path.display());
        }
    }
    Ok(())
}

/// Decides the scan area: full glass for place-anywhere auto-crop, or a corner box when requested.
fn resolve_scan_area(
    use_full_bed: bool,
    width_mm: f64,
    height_mm: f64,
    margin_mm: f64,
    corner: AlignmentCorner,
    bed_w: Option<f64>,
    bed_h: Option<f64>,
) -> Result<(ScanRectMm, &'static str)> {
    if use_full_bed {
        if let (Some(bw), Some(bh)) = (bed_w, bed_h) {
            return Ok((
                ScanRectMm {
                    left: 0.0,
                    top: 0.0,
                    width: bw,
                    height: bh,
                },
                "full-glass (place anywhere)",
            ));
        }
    }
    let rect = compute_scan_rect(width_mm, height_mm, margin_mm, corner, bed_w, bed_h)?;
    Ok((rect, corner.as_str()))
}

fn print_quick_guide() {
    println!(
        "sanely v{} — Fast, secure command-line scanning powered by SANE\n",
        self_manage::CURRENT_VERSION
    );
    println!("Quick start:");
    println!("  sanely a4                         Scan an A4 document to PDF");
    println!("  sanely a4 --multi                 Scan multiple pages into one PDF");
    println!("  sanely id                         Scan front & back of an ID card onto one page");
    println!("  sanely photo                      Scan and auto-split photos at 600 DPI");
    println!("  sanely a4 --lang tur              Scan a searchable Turkish PDF (OCR)\n");
    println!("Manage:");
    println!("  sanely devices                    List connected scanners");
    println!("  sanely presets                    List presets (use `sanely preset` to create/edit/delete)");
    println!("  sanely config show                View or change defaults (folder, scanner, corner, language)");
    println!("  sanely ocr list                   List or install OCR language packs");
    println!("  sanely update / uninstall         Update or remove sanely\n");
    println!("Run `sanely --help` for all options.");
}

fn cmd_scan(cfg: &AppConfig, args: &ScanArgs) -> Result<()> {
    let Some(preset_arg) = &args.preset else {
        print_quick_guide();
        return Ok(());
    };

    let all_presets = cfg.all_presets()?;
    let key = preset_arg.trim().to_ascii_lowercase();
    let preset = all_presets.get(&key).with_context(|| {
        let names: Vec<&str> = all_presets.keys().map(String::as_str).collect();
        format!(
            "Unknown preset '{}'.\n  Available presets: {}\n  Create a new one:  sanely preset create {} --size 10x5",
            preset_arg,
            names.join(", "),
            key
        )
    })?;

    let (width_mm, height_mm) = match &args.size {
        Some(raw) => parse_dimensions_cm(raw)?,
        None => (preset.width_mm, preset.height_mm),
    };
    let dpi = args.dpi.unwrap_or(preset.dpi);
    let color_mode = args.resolved_color_mode().unwrap_or(preset.color_mode);
    let format = args.format.map(Into::into).unwrap_or(preset.format);

    let enable_ocr = if args.no_ocr {
        false
    } else if args.ocr || args.ocr_lang.is_some() {
        true
    } else {
        preset.ocr
    };
    if enable_ocr && format != OutputFormat::Pdf {
        bail!("--ocr only works with PDF output (pass --format pdf or --no-ocr).");
    }
    let ocr_lang = args
        .ocr_lang
        .as_deref()
        .or(preset.ocr_lang.as_deref())
        .unwrap_or(&cfg.ocr_lang);

    let corner_radius_mm = if args.no_round_corners {
        0.0
    } else {
        match args.round_corners {
            None => preset.round_corners_mm,
            Some(None) => standard_sizes_mm::ID1_CORNER_RADIUS,
            Some(Some(r)) => r,
        }
    };
    let page_margin_mm = args.margin.unwrap_or(preset.margin_mm);
    let rotate_deg = args.rotate.unwrap_or(preset.rotate_deg);
    let single_sided = if args.single_sided {
        true
    } else if args.double_sided {
        false
    } else {
        preset.single_sided
    };
    let separate_pages = if args.separate_pages {
        true
    } else if args.combined_page {
        false
    } else {
        preset.separate_pages
    };

    let transparent_corners = format == OutputFormat::Png;
    let device = args.device.clone().or_else(|| cfg.default_device.clone());
    let save_dir = args
        .save
        .clone()
        .unwrap_or_else(|| cfg.resolve_output_dir());

    let auto_crop = if args.auto_crop {
        true
    } else if args.no_crop {
        false
    } else {
        preset.auto_crop
    };
    let use_full_bed = auto_crop && args.corner.is_none() && args.size.is_none();
    let corner: AlignmentCorner = args.corner.map(Into::into).unwrap_or(cfg.alignment_corner);
    let margin_mm = if auto_crop && !use_full_bed {
        cfg.safety_margin_mm.max(CORNER_AUTO_CROP_MARGIN_MM)
    } else {
        cfg.safety_margin_mm
    };

    if args.dry_run {
        let out_path = resolve_output_path(args.output.as_deref(), &save_dir, &preset.name, format)?;
        println!("Dry run (no scan executed):");
        println!("  Preset:    {}", preset.name);
        if !args.input.is_empty() {
            let names: Vec<String> = args
                .input
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            println!("  Input:     {}", names.join(", "));
        } else {
            let caps = query_capabilities(device.as_deref()).ok();
            let (bed_w, bed_h) = caps
                .as_ref()
                .map(|c| (c.bed_width_mm, c.bed_height_mm))
                .unwrap_or((None, None));
            let (rect, area_label) = resolve_scan_area(
                use_full_bed,
                width_mm,
                height_mm,
                margin_mm,
                corner,
                bed_w,
                bed_h,
            )?;
            println!(
                "  Device:    {}",
                device.as_deref().unwrap_or("(auto-detect)")
            );
            println!(
                "  Scanner:   {}",
                if caps.is_some() {
                    "connected (limits verified via SANE)"
                } else {
                    "not connected (using preset geometry)"
                }
            );
            println!(
                "  Area:      left={:.1} mm, top={:.1} mm, width={:.1} mm, height={:.1} mm ({})",
                rect.left, rect.top, rect.width, rect.height, area_label
            );
        }
        println!("  Auto-crop: {}", if auto_crop { "on" } else { "off" });
        if corner_radius_mm > 0.0 {
            println!("  Corners:   rounded ({:.2} mm)", corner_radius_mm);
        }
        if rotate_deg != 0 {
            println!("  Rotate:    {} degrees clockwise", rotate_deg);
        }
        if enable_ocr {
            println!("  OCR:       on (language: {})", ocr_lang);
        }
        println!("  Quality:   {} DPI, {} mode", dpi, color_mode.as_str());
        println!("  Format:    {}", format.as_str());
        println!("  Output:    {}", out_path.display());
        return Ok(());
    }

    let workspace = PrivateWorkspace::new()?;
    let mut raw_paths: Vec<PathBuf> = Vec::new();
    let mut pages: Vec<ScannedPage> = Vec::new();

    if !args.input.is_empty() {
        println!("Loading {} input file(s)...", args.input.len());
        let loaded = input::load_input_images(&args.input, dpi)?;
        let effective_mode = args.resolved_color_mode().or(if preset.color_mode != ColorMode::Color {
            Some(preset.color_mode)
        } else {
            None
        });
        let converted: Vec<DynamicImage> = loaded
            .into_iter()
            .map(|img| match effective_mode {
                Some(m) => input::apply_color_mode(img, m),
                None => img,
            })
            .collect();

        if preset.workflow == WorkflowKind::IdCard
            && converted.len() == 2
            && !separate_pages
            && !single_sided
        {
            let front = crop_single_side(converted[0].clone(), dpi, auto_crop);
            let back = crop_single_side(converted[1].clone(), dpi, auto_crop);
            let combined =
                compose_id_front_and_back(&front, &back, dpi, page_margin_mm, corner_radius_mm);
            pages.push(ScannedPage {
                image: combined,
                dpi,
            });
        } else {
            let allow_multiple = preset.workflow == WorkflowKind::Photo;
            for img in converted {
                process_captured_image(
                    img,
                    dpi,
                    auto_crop,
                    allow_multiple,
                    corner_radius_mm,
                    transparent_corners,
                    &mut pages,
                );
            }
        }
    } else {
        let caps = query_capabilities(device.as_deref())?;
        validate_dpi(dpi, &caps.resolutions)?;
        let sane_mode = resolve_sane_mode(color_mode, &caps.modes)?;
        let (rect, _) = resolve_scan_area(
            use_full_bed,
            width_mm,
            height_mm,
            margin_mm,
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

        if preset.workflow == WorkflowKind::IdCard && !args.multi && args.pages.is_none() {
            run_id_workflow(
                &req,
                &workspace,
                auto_crop,
                single_sided,
                separate_pages,
                page_margin_mm,
                corner_radius_mm,
                transparent_corners,
                &mut raw_paths,
                &mut pages,
            )?;
        } else if args.multi {
            let allow_multiple = preset.workflow == WorkflowKind::Photo;
            let mut page_num = 1usize;
            loop {
                println!("Scanning page {page_num}...");
                let img = capture_and_store(&req, &workspace, page_num, &mut raw_paths)?;
                process_captured_image(
                    img,
                    dpi,
                    auto_crop,
                    allow_multiple,
                    corner_radius_mm,
                    transparent_corners,
                    &mut pages,
                );

                if !prompt_continue(
                    "Press Enter to scan the next page, or type 'q' then Enter to finish: ",
                )? {
                    break;
                }
                page_num += 1;
            }
        } else {
            let allow_multiple = preset.workflow == WorkflowKind::Photo;
            let total = args.pages.unwrap_or(1);
            if total == 0 {
                bail!("Page count must be at least 1.");
            }
            for page_num in 1..=total {
                if page_num > 1 {
                    prompt_enter(&format!(
                        "Place page {page_num} on the scanner, then press Enter: "
                    ))?;
                }
                println!("Scanning page {page_num} of {total}...");
                let img = capture_and_store(&req, &workspace, page_num, &mut raw_paths)?;
                process_captured_image(
                    img,
                    dpi,
                    auto_crop,
                    allow_multiple,
                    corner_radius_mm,
                    transparent_corners,
                    &mut pages,
                );
            }
        }
    }

    if rotate_deg != 0 {
        for page in &mut pages {
            page.image = apply_rotation(&page.image, rotate_deg);
        }
    }

    let dest = resolve_output_path(args.output.as_deref(), &save_dir, &preset.name, format)?;
    let written = if enable_ocr {
        println!("Running OCR ({ocr_lang}) to build searchable PDF...");
        let auto_rotate = args.rotate.is_none() && preset.rotate_deg == 0;
        ocr::save_searchable_pdf(&pages, ocr_lang, auto_rotate, &dest)?;
        vec![dest.clone()]
    } else {
        save_pages(&pages, format, &dest)?
    };

    if args.keep_raw {
        copy_raw_files(&raw_paths, &dest)?;
    }

    for path in &written {
        println!("Saved: {}", path.display());
    }

    Ok(())
}

fn capture_and_store(
    req: &ScanRequest,
    workspace: &PrivateWorkspace,
    index: usize,
    raw_paths: &mut Vec<PathBuf>,
) -> Result<DynamicImage> {
    let bytes = scan_page(req)?;
    let raw_path = workspace.write_private_file(&format!("scan-{index:02}.png"), &bytes)?;
    raw_paths.push(raw_path);
    image::load_from_memory(&bytes).context("Failed to decode scanned PNG image from SANE.")
}

fn process_captured_image(
    img: DynamicImage,
    dpi: u32,
    auto_crop: bool,
    allow_multiple: bool,
    corner_radius_mm: f64,
    transparent_corners: bool,
    pages: &mut Vec<ScannedPage>,
) {
    if !auto_crop {
        let final_img = apply_rounded_corners(&img, corner_radius_mm, dpi, transparent_corners);
        pages.push(ScannedPage {
            image: final_img,
            dpi,
        });
        return;
    }

    match detect_and_crop(&img, dpi, allow_multiple) {
        DetectionOutcome::Cropped(items) => {
            if items.len() > 1 {
                println!("Detected {} items on the scanner glass.", items.len());
            }
            for item in items {
                let final_img =
                    apply_rounded_corners(&item, corner_radius_mm, dpi, transparent_corners);
                pages.push(ScannedPage {
                    image: final_img,
                    dpi,
                });
            }
        }
        DetectionOutcome::FallbackOriginal => {
            println!("Note: Could not detect clear edges against the scanner lid. Keeping the full scan.");
            pages.push(ScannedPage { image: img, dpi });
        }
    }
}

fn crop_single_side(img: DynamicImage, dpi: u32, auto_crop: bool) -> DynamicImage {
    if !auto_crop {
        return img;
    }
    match detect_and_crop(&img, dpi, false) {
        DetectionOutcome::Cropped(mut items) if !items.is_empty() => items.remove(0),
        _ => {
            println!("Note: Could not detect clear card edges. Keeping the full scan.");
            img
        }
    }
}

fn run_id_workflow(
    req: &ScanRequest,
    workspace: &PrivateWorkspace,
    auto_crop: bool,
    single_sided: bool,
    separate_pages: bool,
    outer_margin_mm: f64,
    corner_radius_mm: f64,
    transparent_corners: bool,
    raw_paths: &mut Vec<PathBuf>,
    pages: &mut Vec<ScannedPage>,
) -> Result<()> {
    println!("Scanning front of ID card...");
    let raw_front = capture_and_store(req, workspace, 1, raw_paths)?;
    let front = crop_single_side(raw_front, req.dpi, auto_crop);

    if single_sided {
        let final_front =
            apply_rounded_corners(&front, corner_radius_mm, req.dpi, transparent_corners);
        pages.push(ScannedPage {
            image: final_front,
            dpi: req.dpi,
        });
        return Ok(());
    }

    if !prompt_flip_id()? {
        let final_front =
            apply_rounded_corners(&front, corner_radius_mm, req.dpi, transparent_corners);
        pages.push(ScannedPage {
            image: final_front,
            dpi: req.dpi,
        });
        return Ok(());
    }

    println!("Scanning back of ID card...");
    let raw_back = capture_and_store(req, workspace, 2, raw_paths)?;
    let back = crop_single_side(raw_back, req.dpi, auto_crop);

    if separate_pages {
        pages.push(ScannedPage {
            image: apply_rounded_corners(&front, corner_radius_mm, req.dpi, transparent_corners),
            dpi: req.dpi,
        });
        pages.push(ScannedPage {
            image: apply_rounded_corners(&back, corner_radius_mm, req.dpi, transparent_corners),
            dpi: req.dpi,
        });
    } else {
        let combined =
            compose_id_front_and_back(&front, &back, req.dpi, outer_margin_mm, corner_radius_mm);
        pages.push(ScannedPage {
            image: combined,
            dpi: req.dpi,
        });
    }

    Ok(())
}

fn copy_raw_files(raw_paths: &[PathBuf], dest: &Path) -> Result<()> {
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

fn apply_rotation(img: &DynamicImage, degrees: u16) -> DynamicImage {
    match degrees {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img.clone(),
    }
}

fn prompt_flip_id() -> Result<bool> {
    print!("Flip the ID card, then press Enter (or type 's' then Enter for single-sided): ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let trimmed = line.trim().to_ascii_lowercase();
    Ok(trimmed != "s" && trimmed != "single" && trimmed != "q" && trimmed != "n")
}
