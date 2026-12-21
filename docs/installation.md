# Installation & Updates

[Back to README](../README.md)

## One-Line Install (Linux)

```bash
curl -fsSL https://raw.githubusercontent.com/aloglu/sanely/main/install.sh | sh
```

The installer:
1. Detects your Linux CPU architecture (`x86_64` or `aarch64`).
2. Downloads the latest release binary and `SHA256SUMS` over HTTPS.
3. Verifies the SHA-256 checksum before installing.
4. Places `sanely` in `~/.local/bin/sanely` (override with `SANELY_INSTALL_DIR`).

## Build From Source

If you have Rust installed:

```bash
cargo install --git https://github.com/aloglu/sanely
```

Or from a local checkout:

```bash
cargo install --path .
```

## System Dependencies

| Tool | Required? | Purpose |
| :--- | :--- | :--- |
| `scanimage` (SANE) | Required for hardware scanning | Talks to USB and network scanners |
| `tesseract` | Optional | Adds searchable text (`--ocr`) to PDFs |
| `pdftoppm` (poppler) | Optional | Reads existing PDF files via `--input` |

Install on common Linux distributions:

* **Arch Linux:** `sudo pacman -S sane tesseract tesseract-data-eng poppler`
* **Debian / Ubuntu:** `sudo apt install sane-utils tesseract-ocr poppler-utils`
* **Fedora:** `sudo dnf install sane-backends tesseract poppler-utils`

## Updating

Update `sanely` in place with SHA-256 checksum verification:

```bash
sanely update
```

Check whether a newer version exists without installing:

```bash
sanely update --check
```

## Uninstalling

Remove the `sanely` binary (keeps your settings and OCR language packs):

```bash
sanely uninstall
```

Remove the binary **and** delete `~/.config/sanely` and `~/.local/share/sanely`:

```bash
sanely uninstall --purge
```

Skip the confirmation prompt with `--yes` (`-y`).

---

Next: [Scanning Workflows](scanning.md)
