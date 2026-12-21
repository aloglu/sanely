# Scanning Workflows

[Back to README](../README.md) | [Presets](presets.md) | [Searchable PDFs (OCR)](ocr.md)

## Checking Your Scanner

List connected scanners, glass dimensions, supported color modes, and DPI values:

```bash
sanely devices
```

## Documents (`a4`, `a5`, `letter`)

Document presets scan in color at 300 DPI, save as PDF, and keep exact paper dimensions (auto-crop is off so white paper margins, logos, and stamps are never cut off).

```bash
sanely a4                          # Single A4 page to PDF
sanely a4 --multi                  # Multi-page PDF (press Enter per page, q to finish)
sanely a4 --pages 3                # Scan exactly 3 pages into one PDF
sanely a5                          # Single A5 page
sanely letter                      # US Letter page
```

## IDs and Passports (`id`, `passport`)

Place the item **anywhere on the scanner glass** (even slightly tilted). `sanely` scans the glass, straightens the item, and trims past soft scanner shadows right to the edges.

```bash
sanely id                          # Front & back stacked neatly on one PDF page
sanely id --round-corners          # Clean rounded corners (standard 3.18 mm curve)
sanely id --round-corners 5        # Custom 5 mm corner curve
sanely id --separate-pages         # Save front & back as 2 PDF pages
sanely id --single-sided           # Skip the flip prompt
sanely id --single-sided --format png --round-corners   # PNG with transparent corners
sanely id --margin 10              # Add a 10 mm white border for printing
sanely passport                    # Open passport spread
```

## Photographs (`photo`)

Photos scan in color at 600 DPI and save as PNG by default. Place multiple photos on the glass at once and `sanely` splits, straightens, and saves each photo as its own file.

```bash
sanely photo                       # Auto-split one or more photos into PNG files
sanely photo --format jpeg         # Save as JPEG instead
```

## Common Scan Options

* **Color modes:** `--color` (default), `--gray` (grayscale), `--bw` (pure black and white).
* **Sharpness:** `--dpi 300` or `--dpi 600` (validated live against your scanner).
* **Rotation:** `--rotate 90`, `--rotate 180`, or `--rotate 270` (clockwise).
* **Custom size & fast corner scan:** `--size 10x5 --corner top-left` (dimensions in cm).
* **Cropping override:** `--auto-crop` or `--no-crop`.
* **Output location:** `--save ~/Desktop` (folder) or `-o ~/Documents/report.pdf` (exact file).
* **Preview without scanning:** `--dry-run`.
* **Keep raw uncropped PNGs:** `--keep-raw`.

---

Next: [Presets](presets.md)
