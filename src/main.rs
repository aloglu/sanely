mod cli;
mod config;
mod input;
mod ocr;
mod output;
mod presets;
mod sane;
mod self_manage;
mod ui;
mod vision;

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::DynamicImage;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::{Cli, Command, ConfigAction, OcrAction, PresetAction, PresetModifyArgs, ScanArgs};
use crate::config::{
    AlignmentCorner, AppConfig, CustomPresetConfig, config_file_path, default_documents_dir,
    expand_tilde, validate_preset_name,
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
        ui::print_error(&format!("{err:#}"));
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
        let caps = ui::with_spinner(&format!("Reading options for {dev}..."), || {
            query_capabilities(Some(dev))
        })?;
        print_device_section(dev, None, &caps);
        return Ok(());
    }

    let devices = ui::with_spinner("Searching for SANE scanners...", list_devices)?;
    if devices.is_empty() {
        ui::print_note("No SANE scanners found.");
        println!("{}", ui::dim("Check that your scanner is powered on and connected."));
        return Ok(());
    }

    for (idx, dev) in devices.iter().enumerate() {
        if idx > 0 {
            println!();
        }
        let model = format!("{} {} ({})", dev.vendor, dev.model, dev.device_type);
        let caps = ui::with_spinner(&format!("Reading capabilities for {}...", dev.model), || {
            query_capabilities(Some(&dev.id))
        })
        .ok();
        if let Some(c) = caps {
            print_device_section(&dev.id, Some(&model), &c);
        } else {
            ui::print_section(
                &dev.id,
                None,
                &[("model", model), ("status", "Could not read options".into())],
            );
        }
    }

    Ok(())
}

fn print_device_section(device_id: &str, model: Option<&str>, caps: &sane::ScannerCapabilities) {
    let mut rows: Vec<(&str, String)> = Vec::new();
    if let Some(m) = model {
        rows.push(("model", m.to_string()));
    }
    if let (Some(w), Some(h)) = (caps.bed_width_mm, caps.bed_height_mm) {
        rows.push((
            "glass",
            format!(
                "{:.1} x {:.1} cm ({:.1} x {:.1} mm)",
                w / MM_PER_CM,
                h / MM_PER_CM,
                w,
                h
            ),
        ));
    }
    if !caps.modes.is_empty() {
        rows.push(("modes", caps.modes.join(", ")));
    }
    match &caps.resolutions {
        sane::ResolutionSpec::Discrete(vals) => {
            let list: Vec<String> = vals.iter().map(ToString::to_string).collect();
            rows.push(("dpi", list.join(", ")));
        }
        sane::ResolutionSpec::Range { min, max, step } => {
            let label = match step {
                Some(s) => format!("{min}..{max} (step {s})"),
                None => format!("{min}..{max}"),
            };
            rows.push(("dpi", label));
        }
        sane::ResolutionSpec::Unknown => {}
    }
    if !caps.sources.is_empty() {
        rows.push(("sources", caps.sources.join(", ")));
    }
    ui::print_section(device_id, None, &rows);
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
            ui::print_success(&format!("Deleted preset '{}'.", name.trim().to_ascii_lowercase()));
            Ok(())
        }
        PresetAction::Reset { name } => {
            cfg.reset_presets(name.as_deref())?;
            cfg.save()?;
            match name {
                Some(n) => ui::print_success(&format!(
                    "Reset preset '{}' to default.",
                    n.trim().to_ascii_lowercase()
                )),
                None => ui::print_success("Reset all built-in presets to defaults."),
            }
            Ok(())
        }
    }
}

fn cmd_preset_list(cfg: &AppConfig) -> Result<()> {
    let presets = cfg.all_presets()?;
    if presets.is_empty() {
        ui::print_note("No presets found. Run `sanely preset reset` or `sanely preset create`.");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = presets
        .values()
        .map(|preset| {
            let size = format!(
                "{:.1} x {:.1}",
                preset.width_mm / MM_PER_CM,
                preset.height_mm / MM_PER_CM
            );
            vec![
                preset.name.clone(),
                size,
                preset.dpi.to_string(),
                preset.color_mode.as_str().to_string(),
                preset.format.as_str().to_string(),
                if preset.auto_crop { "auto" } else { "fixed" }.to_string(),
                preset.description.clone(),
            ]
        })
        .collect();
    ui::print_table(
        &["Preset", "Size (cm)", "DPI", "Mode", "Format", "Crop", "Description"],
        &rows,
    );
    Ok(())
}

fn cmd_preset_show(cfg: &AppConfig, raw_name: &str) -> Result<()> {
    let all = cfg.all_presets()?;
    let key = raw_name.trim().to_ascii_lowercase();
    let p = all
        .get(&key)
        .with_context(|| format!("Unknown preset '{raw_name}'."))?;

    let mut rows = vec![
        (
            "size",
            format!("{:.1} x {:.1} cm", p.width_mm / MM_PER_CM, p.height_mm / MM_PER_CM),
        ),
        ("dpi", p.dpi.to_string()),
        ("mode", p.color_mode.as_str().to_string()),
        ("format", p.format.as_str().to_string()),
        ("crop", if p.auto_crop { "auto" } else { "fixed" }.to_string()),
    ];
    if p.workflow == WorkflowKind::IdCard {
        rows.push((
            "sides",
            if p.single_sided {
                "single-sided"
            } else if p.separate_pages {
                "front & back (2 pages)"
            } else {
                "front & back (1 page)"
            }
            .to_string(),
        ));
    }
    if p.round_corners_mm > 0.0 {
        rows.push(("corners", format!("rounded ({:.2} mm)", p.round_corners_mm)));
    }
    if p.margin_mm > 0.0 {
        rows.push(("margin", format!("{:.1} mm", p.margin_mm)));
    }
    if p.rotate_deg != 0 {
        rows.push(("rotate", format!("{}° clockwise", p.rotate_deg)));
    }
    if p.ocr {
        let lang = p.ocr_lang.as_deref().unwrap_or(&cfg.ocr_lang);
        rows.push(("ocr", lang.to_string()));
    }

    ui::print_section(&p.name, Some(&p.description), &rows);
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
    ui::print_success(&format!("Created preset '{name}'."));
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
    ui::print_success(&format!("Updated preset '{key}'."));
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
        let radius = rc.unwrap_or(standard_sizes_mm::ID1_CORNER_RADIUS);
        if !radius.is_finite() || radius < 0.0 {
            bail!("--round-corners must be zero or positive.");
        }
        preset.round_corners_mm = radius;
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
            for part in lang.split('+') {
                ocr::validate_lang_code(part)?;
            }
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
            ui::print_success(&format!("Created settings file at {}", path.display()));
        }
        ConfigAction::Path => {
            let path = config_file_path()?;
            println!("{}", path.display());
        }
        ConfigAction::Show => {
            let path = config_file_path()?;
            ui::print_section(
                "Global Settings",
                None,
                &[
                    ("file", path.display().to_string()),
                    ("folder", cfg.resolve_output_dir().display().to_string()),
                    (
                        "scanner",
                        cfg.default_device
                            .as_deref()
                            .unwrap_or("auto-detect")
                            .to_string(),
                    ),
                    ("corner", cfg.alignment_corner.as_str().to_string()),
                    ("language", cfg.ocr_lang.clone()),
                ],
            );
        }
        ConfigAction::Set { key, value } => {
            match key.trim().to_ascii_lowercase().as_str() {
                "folder" | "output-dir" | "save" => {
                    let expanded = expand_tilde(Path::new(&value));
                    cfg.output_dir = Some(expanded.clone());
                    cfg.save()?;
                    ui::print_success(&format!("Saved default folder: {}", expanded.display()));
                }
                "scanner" | "device" => {
                    cfg.default_device = Some(value.clone());
                    cfg.save()?;
                    ui::print_success(&format!("Saved default scanner: {value}"));
                }
                "corner" => {
                    let corner = AlignmentCorner::parse(&value)?;
                    cfg.alignment_corner = corner;
                    cfg.save()?;
                    ui::print_success(&format!("Saved default corner: {}", corner.as_str()));
                }
                "language" | "lang" | "ocr-lang" => {
                    for part in value.split('+') {
                        ocr::validate_lang_code(part)?;
                    }
                    cfg.ocr_lang = value.clone();
                    cfg.save()?;
                    ui::print_success(&format!("Saved default OCR language: {value}"));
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
                    ui::print_success("Reset folder to default.");
                }
                "scanner" | "device" => {
                    cfg.default_device = None;
                    cfg.save()?;
                    ui::print_success("Reset scanner to auto-detect.");
                }
                "corner" => {
                    cfg.alignment_corner = AlignmentCorner::TopLeft;
                    cfg.save()?;
                    ui::print_success("Reset corner to top-left.");
                }
                "language" | "lang" | "ocr-lang" => {
                    cfg.ocr_lang = "eng".to_string();
                    cfg.save()?;
                    ui::print_success("Reset OCR language to eng.");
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
            let dir = ocr::active_tessdata_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(none)".to_string());
            if langs.is_empty() {
                ui::print_note("No OCR languages installed. Install one with: sanely ocr install eng");
            } else {
                ui::print_section(
                    "OCR Languages",
                    None,
                    &[("installed", langs.join(", ")), ("folder", dir)],
                );
            }
        }
        OcrAction::Install { lang } => {
            let path = ui::with_spinner(
                &format!("Downloading high-accuracy OCR language '{lang}'..."),
                || ocr::install_language(&lang),
            )?;
            ui::print_success(&format!(
                "Installed OCR language '{lang}' to {}",
                path.display()
            ));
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
    if use_full_bed
        && let (Some(bw), Some(bh)) = (bed_w, bed_h)
    {
        return Ok((
            ScanRectMm {
                left: 0.0,
                top: 0.0,
                width: bw,
                height: bh,
            },
            "full glass",
        ));
    }
    let rect = compute_scan_rect(width_mm, height_mm, margin_mm, corner, bed_w, bed_h)?;
    Ok((rect, corner.as_str()))
}

fn print_quick_guide() {
    println!(
        "{}  {}",
        ui::title(&format!("sanely v{}", self_manage::CURRENT_VERSION)),
        ui::dim("Sane command-line scanning for Linux, powered by SANE")
    );
    println!();

    ui::print_command_groups(&[
        (
            "Scanning",
            &[
                ("sanely a4", "Scan an A4 document to PDF"),
                ("sanely a4 --multi", "Scan multiple pages into one PDF"),
                ("sanely id", "Scan front & back of an ID card"),
                ("sanely photo", "Scan and split photos at 600 DPI"),
                ("sanely a4 --ocr", "Scan a searchable PDF (OCR)"),
            ],
        ),
        (
            "Management",
            &[
                ("sanely devices", "List connected scanners"),
                ("sanely preset list", "List or manage presets"),
                ("sanely config show", "View or change global defaults"),
                ("sanely ocr list", "List or install OCR languages"),
                ("sanely update", "Update sanely to the latest release"),
                ("sanely uninstall", "Remove sanely from this machine"),
            ],
        ),
    ]);
    println!();
    println!("{}", ui::dim("Run `sanely --help` for all options."));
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
    if dpi == 0 {
        bail!("DPI must be greater than zero.");
    }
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
    if !corner_radius_mm.is_finite() || corner_radius_mm < 0.0 {
        bail!("--round-corners must be zero or positive.");
    }
    let page_margin_mm = args.margin.unwrap_or(preset.margin_mm);
    if !page_margin_mm.is_finite() || page_margin_mm < 0.0 {
        bail!("--margin must be zero or positive.");
    }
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
        .as_deref()
        .map(expand_tilde)
        .unwrap_or_else(|| cfg.resolve_output_dir());
    let explicit_output = args.output.as_deref().map(expand_tilde);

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
        let out_path = resolve_output_path(
            explicit_output.as_deref(),
            &save_dir,
            &preset.name,
            format,
            false,
        )?;
        let mut rows: Vec<(&str, String)> = vec![("preset", preset.name.clone())];
        if !args.input.is_empty() {
            let names: Vec<String> = args
                .input
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            rows.push(("input", names.join(", ")));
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
            let dev_name = device.as_deref().unwrap_or("auto-detect");
            let status = if caps.is_some() {
                "connected"
            } else {
                "not connected"
            };
            rows.push(("scanner", format!("{dev_name} ({status})")));
            rows.push((
                "area",
                format!("{:.1} x {:.1} mm ({area_label})", rect.width, rect.height),
            ));
        }
        rows.push(("crop", if auto_crop { "auto" } else { "fixed" }.to_string()));
        if corner_radius_mm > 0.0 {
            rows.push(("corners", format!("rounded ({:.2} mm)", corner_radius_mm)));
        }
        if rotate_deg != 0 {
            rows.push(("rotate", format!("{rotate_deg}° clockwise")));
        }
        if enable_ocr {
            rows.push(("ocr", ocr_lang.to_string()));
        }
        rows.push(("quality", format!("{} DPI, {}", dpi, color_mode.as_str())));
        rows.push(("format", format.as_str().to_string()));
        rows.push(("output", out_path.display().to_string()));

        ui::print_section("Dry Run", None, &rows);
        return Ok(());
    }

    let workspace = PrivateWorkspace::new()?;
    let mut raw_paths: Vec<PathBuf> = Vec::new();
    let mut pages: Vec<ScannedPage> = Vec::new();

    if !args.input.is_empty() {
        let loaded = ui::with_spinner(
            &format!("Loading {} input file(s)...", args.input.len()),
            || input::load_input_images(&args.input, dpi),
        )?;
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
            let id_opts = IdWorkflowOptions {
                auto_crop,
                single_sided,
                separate_pages,
                outer_margin_mm: page_margin_mm,
                corner_radius_mm,
                transparent_corners,
            };
            run_id_workflow(&req, &workspace, &id_opts, &mut raw_paths, &mut pages)?;
        } else if args.multi {
            let allow_multiple = preset.workflow == WorkflowKind::Photo;
            let mut page_num = 1usize;
            loop {
                let img = capture_and_store(
                    &format!("Scanning page {page_num}..."),
                    &req,
                    &workspace,
                    page_num,
                    &mut raw_paths,
                )?;
                process_captured_image(
                    img,
                    dpi,
                    auto_crop,
                    allow_multiple,
                    corner_radius_mm,
                    transparent_corners,
                    &mut pages,
                );

                let choice = ui::select_option(
                    "What next?",
                    &["Scan next page", "Finish and save"],
                    0,
                )?;
                if choice != 0 {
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
                    ui::wait_for_enter(&format!(
                        "Place page {page_num} on the scanner, then press Enter: "
                    ))?;
                }
                let img = capture_and_store(
                    &format!("Scanning page {page_num} of {total}..."),
                    &req,
                    &workspace,
                    page_num,
                    &mut raw_paths,
                )?;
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

    let dest = resolve_output_path(
        explicit_output.as_deref(),
        &save_dir,
        &preset.name,
        format,
        true,
    )?;
    let written = if enable_ocr {
        let auto_rotate = args.rotate.is_none() && preset.rotate_deg == 0;
        let rotated = ui::with_spinner(
            &format!("Running OCR ({ocr_lang}) to build searchable PDF..."),
            || ocr::save_searchable_pdf(&pages, ocr_lang, auto_rotate, &dest),
        )?;
        for (page_num, deg) in rotated {
            ui::print_note(&format!("Auto-rotated page {page_num} by {deg} degrees for OCR."));
        }
        vec![dest.clone()]
    } else {
        save_pages(&pages, format, &dest)?
    };

    if args.keep_raw {
        copy_raw_files(&raw_paths, &dest)?;
    }

    for path in &written {
        ui::print_success(&format!("Saved: {}", path.display()));
    }

    Ok(())
}

fn capture_and_store(
    label: &str,
    req: &ScanRequest,
    workspace: &PrivateWorkspace,
    index: usize,
    raw_paths: &mut Vec<PathBuf>,
) -> Result<DynamicImage> {
    let bytes = ui::with_spinner(label, || scan_page(req))?;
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
                ui::print_success(&format!("Detected {} items on the scanner glass.", items.len()));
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
            ui::print_note("Could not detect clear edges against the scanner lid. Keeping the full scan.");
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
            ui::print_note("Could not detect clear card edges. Keeping the full scan.");
            img
        }
    }
}

struct IdWorkflowOptions {
    auto_crop: bool,
    single_sided: bool,
    separate_pages: bool,
    outer_margin_mm: f64,
    corner_radius_mm: f64,
    transparent_corners: bool,
}

fn run_id_workflow(
    req: &ScanRequest,
    workspace: &PrivateWorkspace,
    opts: &IdWorkflowOptions,
    raw_paths: &mut Vec<PathBuf>,
    pages: &mut Vec<ScannedPage>,
) -> Result<()> {
    let raw_front = capture_and_store(
        "Scanning front of ID card...",
        req,
        workspace,
        1,
        raw_paths,
    )?;
    let front = crop_single_side(raw_front, req.dpi, opts.auto_crop);

    if opts.single_sided {
        let final_front = apply_rounded_corners(
            &front,
            opts.corner_radius_mm,
            req.dpi,
            opts.transparent_corners,
        );
        pages.push(ScannedPage {
            image: final_front,
            dpi: req.dpi,
        });
        return Ok(());
    }

    let choice = ui::select_option(
        "Flip the ID card — what next?",
        &["Scan back of ID card", "Finish (single-sided)"],
        0,
    )?;
    if choice != 0 {
        let final_front = apply_rounded_corners(
            &front,
            opts.corner_radius_mm,
            req.dpi,
            opts.transparent_corners,
        );
        pages.push(ScannedPage {
            image: final_front,
            dpi: req.dpi,
        });
        return Ok(());
    }

    let raw_back = capture_and_store(
        "Scanning back of ID card...",
        req,
        workspace,
        2,
        raw_paths,
    )?;
    let back = crop_single_side(raw_back, req.dpi, opts.auto_crop);

    if opts.separate_pages {
        pages.push(ScannedPage {
            image: apply_rounded_corners(
                &front,
                opts.corner_radius_mm,
                req.dpi,
                opts.transparent_corners,
            ),
            dpi: req.dpi,
        });
        pages.push(ScannedPage {
            image: apply_rounded_corners(
                &back,
                opts.corner_radius_mm,
                req.dpi,
                opts.transparent_corners,
            ),
            dpi: req.dpi,
        });
    } else {
        let combined = compose_id_front_and_back(
            &front,
            &back,
            req.dpi,
            opts.outer_margin_mm,
            opts.corner_radius_mm,
        );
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
        ui::print_success(&format!("Saved raw: {}", target.display()));
    }
    Ok(())
}

fn apply_rotation(img: &DynamicImage, degrees: u16) -> DynamicImage {
    match degrees {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img.clone(),
    }
}
