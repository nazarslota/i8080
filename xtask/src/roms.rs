//! `cargo xtask roms`: fills `roms/` with the free software the emulator
//! runs. `roms/README.md` describes each file and where it comes from.
//!
//! `curl` downloads the files, so the workspace builds no TLS stack. Each
//! file must match the SHA-256 of the copy the tests and the guides were
//! written against.

use std::fs;
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::workspace_root;

/// One file in `roms/`.
struct Rom {
    /// The file name in `roms/`.
    name: &'static str,
    /// Where the bytes come from.
    source: Source,
    /// The SHA-256 of the file, in lowercase hex.
    sha256: &'static str,
}

/// Where a [`Rom`] comes from.
enum Source {
    /// A download.
    Url(String),
    /// Bytes that xtask writes itself.
    Bytes(&'static [u8]),
}

/// The CPU diagnostics in the superzazu/8080 emulator.
const CPU_TESTS_URL: &str = "https://raw.githubusercontent.com/superzazu/8080/master/cpu_tests";

/// The MITS paper tapes on the z80pack mirror.
const TAPES_URL: &str = "https://www.icl1900.co.uk/unix4fun/z80pack/ftp/altair/mits-tapes";

/// Mike Douglas's Altair archive on deramp.com.
const DERAMP_URL: &str = "https://deramp.com/downloads/altair/software";

/// The program `roms/README.md` lists at the end: it prints
/// `HELLO, ALTAIR` on the 88-2SIO and halts.
const HELLO_BIN_BYTES: [u8; 32] = [
    0x21, 0x10, 0x00, 0x7E, 0xB7, 0xCA, 0x0E, 0x00, 0xD3, 0x11, 0x23, 0xC3, 0x03, 0x00, 0x76, 0x00,
    0x48, 0x45, 0x4C, 0x4C, 0x4F, 0x2C, 0x20, 0x41, 0x4C, 0x54, 0x41, 0x49, 0x52, 0x0D, 0x0A, 0x00,
];

/// Every file `cargo xtask roms` provides, in the order of the table in
/// `roms/README.md`.
fn roms() -> [Rom; 13] {
    let cpu_test = |name, sha256| Rom {
        name,
        source: Source::Url(format!("{CPU_TESTS_URL}/{name}")),
        sha256,
    };
    let tape = |name: &'static str, sha256| Rom {
        name,
        source: Source::Url(format!("{TAPES_URL}/{}", name.replace(' ', "%20"))),
        sha256,
    };
    let deramp = |name, path, sha256| Rom {
        name,
        source: Source::Url(format!("{DERAMP_URL}/{path}")),
        sha256,
    };
    [
        cpu_test(
            "TST8080.COM",
            "9561c6fb6c99efe3de00eb77e4044fd102151058b39ac2d7bce10483838a08e7",
        ),
        cpu_test(
            "8080PRE.COM",
            "18eb3c79cba42c0718f160be6a1853cb64cdce7aa47d65780189a57bdd98c4e0",
        ),
        cpu_test(
            "CPUTEST.COM",
            "e61a9a75348c774486c2207080ea4effbf6c2367fdace31b0731081a4144030b",
        ),
        cpu_test(
            "8080EXM.COM",
            "6e3286e11bb1a8f47b8ee1280b4a067be813193363e3223c99b0d21912f44aeb",
        ),
        Rom {
            name: "hello.bin",
            source: Source::Bytes(&HELLO_BIN_BYTES),
            sha256: "4ed5bb6f55d91365ee0cf68615adf0c709ec4b9a301b9c8f5cfeea2012b1a14b",
        },
        tape(
            "4K BASIC Ver 4-0.tap",
            "1a55167cc55d252a350b2f40a661559b2b09a423dabc7f4d36f4bdd81c5389ca",
        ),
        tape(
            "8K BASIC Ver 4-0.tap",
            "e610937291d20860ff12068e5bb41edecdd7473097e1344cf504046e120cbb6a",
        ),
        tape(
            "Extended BASIC Ver 4-0.tap",
            "cc16ed9ea7fc1f1f3c189d77046b2e7914248eb4a0924a45e22a74b87b7e32da",
        ),
        tape(
            "Extended BASIC Ver 4-1.tap",
            "05539c6bd3e662473764bd6fc072b30988e032fa0a7f0f4d84dc0d29440a3e37",
        ),
        deramp(
            "DBL.HEX",
            "roms/orginal_roms/DBL.HEX",
            "71c4d830ffc915427c43e83794f0ea823d4a2ee818b8298014468376e8bc3b70",
        ),
        deramp(
            "cpm22b23-56k.dsk",
            "8_inch_floppy/CPM/CPM%202.2/CPM%202.2B/cpm22b23-56k.dsk",
            "3147946aaea02865bdb5a2d63a6be463ba557b0339c6acb97d33db057557a2cc",
        ),
        deramp(
            "Disk BASIC 300-5-F.dsk",
            "8_inch_floppy/BASIC/Disk%20BASIC%20300-5-F.dsk",
            "d5f13b79275a6ec8823440e5e18fd11ad239912831d0e9941582e6bd5dc92f5c",
        ),
        deramp(
            "AltairDOS.dsk",
            "8_inch_floppy/Altair%20DOS/AltairDOS.dsk",
            "9601c642dceb1cf4fcf6a5ed0f933757dc8493979c8a666faeb555f83dd6b0c5",
        ),
    ]
}

/// Downloads or writes each missing file and checks every file in the
/// list. A file with the wrong SHA-256 stops the run and stays as it is.
pub fn run() -> Result<(), String> {
    let dir = workspace_root().join("roms");
    for rom in roms() {
        let path = dir.join(rom.name);
        if path.exists() {
            let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            verify(&rom, &bytes, "move it away and run again")?;
            eprintln!("ok      roms/{}", rom.name);
            continue;
        }
        let bytes = match &rom.source {
            Source::Url(url) => download(url)?,
            Source::Bytes(bytes) => bytes.to_vec(),
        };
        verify(&rom, &bytes, "the source changed the file")?;
        fs::write(&path, &bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("added   roms/{}", rom.name);
    }
    Ok(())
}

/// Fails unless `bytes` hash to the SHA-256 of `rom`; `hint` tells the
/// reader what to do.
fn verify(rom: &Rom, bytes: &[u8], hint: &str) -> Result<(), String> {
    let digest = Sha256::digest(bytes);
    let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual == rom.sha256 {
        Ok(())
    } else {
        Err(format!(
            "roms/{}: SHA-256 {actual}, expected {}; {hint}",
            rom.name, rom.sha256
        ))
    }
}

/// The body of `url`, or an error when `curl` fails or the server answers
/// with an error status.
fn download(url: &str) -> Result<Vec<u8>, String> {
    let mut command = Command::new("curl");
    command.args(["--fail", "--silent", "--show-error", "--location", url]);
    eprintln!("$ curl {url}");
    let output = command
        .output()
        .map_err(|error| format!("curl: {error}; install curl or download {url} by hand"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "curl {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_bin_matches_its_sha256() {
        let hello = find("hello.bin");

        let result = verify(&hello, &HELLO_BIN_BYTES, "");

        assert_eq!(result, Ok(()));
    }

    #[test]
    fn tape_urls_escape_spaces() {
        let tape = find("4K BASIC Ver 4-0.tap");

        let Source::Url(url) = tape.source else {
            panic!()
        };

        assert_eq!(url, format!("{TAPES_URL}/4K%20BASIC%20Ver%204-0.tap"));
    }

    fn find(name: &str) -> Rom {
        roms().into_iter().find(|rom| rom.name == name).unwrap()
    }
}
