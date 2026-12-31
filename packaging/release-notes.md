| Your system | Download |
|---|---|
| Windows | `…-windows-x64-setup.exe`, or `…-windows-arm64-setup.exe` for ARM. The `portable.zip` runs from any folder |
| Debian, Ubuntu, Mint | `….deb` |
| Fedora, openSUSE | `….rpm` |
| Arch, Manjaro | `….pkg.tar.zst` |
| Any other Linux | `….AppImage`, or the `.tar.gz` |

`x86_64` is for Intel and AMD, `aarch64` for ARM. Linux needs glibc 2.35 or later, which came out in 2022.

Windows may warn about an unknown publisher, because the program is not signed. Choose "More info", then "Run anyway".
`SHA256SUMS.txt` holds the checksums, and `gh attestation verify <file> --repo alixsep/adrenaline` proves that a file was
built here from this source.
