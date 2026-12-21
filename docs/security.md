# Security & Privacy

[Back to README](../README.md)

`sanely` handles sensitive personal documents such as IDs, passports, and contracts. It is built with strict local-first security practices.

## Offline by Default

* Normal scanning, cropping, PDF creation, and OCR run **100% offline** on your machine.
* Network access happens **only** when you explicitly run:
  * `sanely ocr install <lang>` (downloads official Tesseract `tessdata_best` over HTTPS), or
  * `sanely update` (checks GitHub Releases and downloads a verified binary over HTTPS).

## Private Temporary Files

* Raw scans, intermediate OCR pages, and rendered PDF pages are written to a private temporary directory with owner-only permissions (`0700` on Unix) and private file modes (`0600`).
* Temporary workspaces are deleted automatically as soon as the command finishes or exits on error.

## No Shell Execution

* External tools (`scanimage`, `tesseract`, `pdftoppm`, `curl`, `sha256sum`) are always invoked directly with explicit argument lists, never through a shell (`sh -c`). Strange file names or device IDs cannot trigger command injection.
* OCR language codes and preset names are strictly validated to prevent path traversal.

## Checksum-Verified Installs and Updates

* Both `install.sh` and `sanely update` download `SHA256SUMS` over HTTPS and verify the binary's SHA-256 checksum before replacing anything.
* Binary replacement uses atomic staging and rename so a failed download never leaves a broken binary behind.
