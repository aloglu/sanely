# Presets

[Back to README](../README.md) | [Scanning Workflows](scanning.md) | [Global Settings](configuration.md)

## Built-in Presets

| Preset | Size (cm) | DPI | Mode | Format | Crop | Workflow |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `a4` | 21.0 × 29.7 | 300 | color | pdf | fixed | Document |
| `a5` | 14.8 × 21.0 | 300 | color | pdf | fixed | Document |
| `letter` | 21.6 × 27.9 | 300 | color | pdf | fixed | Document |
| `id` | 8.6 × 5.4 | 300 | color | pdf | auto | Front & back ID card |
| `passport` | 12.5 × 17.6 | 300 | color | pdf | auto | Bounded booklet |
| `photo` | 10.2 × 15.2 | 600 | color | png | auto | Multi-photo split |

List active presets at any time:

```bash
sanely presets
```

Inspect every setting of one preset:

```bash
sanely preset show id
```

## Editing Built-in or Custom Presets

Save your preferred flags directly onto a preset so you do not have to repeat them. `sanely preset edit` uses the exact same flags as scanning.

```bash
sanely preset edit id --round-corners
sanely preset edit a4 --lang tur
sanely preset edit a4 --bw
sanely preset edit id --margin 10
```

You can still override any saved preset default for a single scan:

```bash
sanely a4 --no-ocr
sanely id --no-round-corners
```

## Creating Custom Presets

```bash
sanely preset create receipt --size 8x20 --bw --auto-crop
sanely preset create card-png --workflow id --format png --round-corners --single-sided
```

Then run your new preset directly:

```bash
sanely receipt
```

## Deleting and Resetting Presets

Delete any custom **or** built-in preset (for example, if you never use US Letter):

```bash
sanely preset delete letter
sanely preset delete receipt
```

Restore one built-in preset—or all built-ins—back to factory defaults:

```bash
sanely preset reset letter
sanely preset reset
```

---

Next: [Searchable PDFs (OCR)](ocr.md)
