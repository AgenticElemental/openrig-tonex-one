//! Property tests and exhaustive invariant proofs for `openrig-core`.

use openrig_core::store::{sha256_bytes, write_atomic};
use openrig_core::updater::compare_semver_str;
use openrig_core::views::eq_panel::{
    db_to_gain_cc, eval_total_mag_db, freq_cc_to_hz, gain_cc_to_db, high_cut_hz, hz_to_freq_cc,
    low_cut_hz, CutSlope, EqBandCfg, EqPanelMode, MultiBandEqCfg, EQ_FLAG_VALID, EQ_MAX_BANDS,
};
use std::cmp::Ordering;

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn u8(&mut self) -> u8 {
        (self.next_u64() & 0xFF) as u8
    }
}

#[test]
fn eq_cut_hz_exhaustive_over_all_u8_values() {
    // Exhaustive proof over all 256 u8 inputs for low_cut_hz and high_cut_hz.
    assert_eq!(low_cut_hz(0), None);
    assert_eq!(
        low_cut_hz(0x80),
        None,
        "high bit must be masked before checking LOW_CUT_OFF"
    );
    let mut prev = 0.0f32;
    for cc in 1u8..=127 {
        let hz = low_cut_hz(cc).expect("1..=127 must be Some");
        assert!(
            hz > prev && (20.0..=600.01).contains(&hz),
            "low_cut_hz({cc}) = {hz}"
        );
        assert_eq!(low_cut_hz(cc | 0x80), Some(hz));
        prev = hz;
    }

    let mut prev_hi = 0.0f32;
    for cc in 0u8..=126 {
        let hz = high_cut_hz(cc).expect("0..=126 must be Some");
        assert!(
            hz > prev_hi && (1500.0..=20_000.01).contains(&hz),
            "high_cut_hz({cc}) = {hz}"
        );
        prev_hi = hz;
    }
    for cc in 127u8..=255 {
        assert_eq!(high_cut_hz(cc), None, "high_cut_hz({cc}) must be None");
    }
}

#[test]
fn eq_32byte_wire_roundtrip_and_7bit_cleanliness() {
    let mut rng = Rng(0xE0_1234_5678_9ABC);
    for _ in 0..1000 {
        let mut cfg = MultiBandEqCfg::default();
        for b in &mut cfg.bands {
            *b = EqBandCfg {
                freq_cc: rng.u8() & 0x7F,
                gain_cc: rng.u8() & 0x7F,
                q_cc: rng.u8() & 0x7F,
            };
        }
        cfg.level_cc = rng.u8() & 0x7F;
        cfg.flags = (rng.u8() & 0x7F) | EQ_FLAG_VALID;
        let bytes = cfg.to_bytes();
        assert!(
            bytes.iter().all(|&b| b < 0x80),
            "EQ wire payload must be 7-bit clean"
        );
        assert_ne!(bytes[31] & EQ_FLAG_VALID, 0);
        let back = MultiBandEqCfg::from_bytes(&bytes);
        assert_eq!(back.bands, cfg.bands);
        assert_eq!(back.level_cc, cfg.level_cc);
        assert_eq!(back.flags, cfg.flags);
    }

    // Monotonicity near-inverses on CC curves.
    assert_eq!(gain_cc_to_db(0), -12.0);
    assert_eq!(gain_cc_to_db(64), 0.0);
    assert_eq!(gain_cc_to_db(127), 12.0);
    assert_eq!(db_to_gain_cc(0.0), 64);
    assert!((gain_cc_to_db(64)).abs() < 0.15);
    assert!((freq_cc_to_hz(hz_to_freq_cc(1000.0)) - 1000.0).abs() < 30.0);
    for cc in 0u8..=127 {
        let f = freq_cc_to_hz(cc);
        assert!(hz_to_freq_cc(f).abs_diff(cc) <= 1);
    }
}

#[test]
fn eval_total_mag_db_includes_low_and_high_cuts() {
    let mut cfg = MultiBandEqCfg::default();
    for i in 0..EQ_MAX_BANDS {
        cfg.bands[i].gain_cc = 64;
    }
    cfg.level_cc = 64;
    cfg.low_cut_cc = 100; // ~290 Hz
    cfg.high_cut_cc = 40; // ~3.4 kHz
    for slope in CutSlope::ALL {
        cfg.low_cut_slope = slope.to_bits();
        cfg.high_cut_slope = slope.to_bits();
        let low_db = eval_total_mag_db(&cfg, EqPanelMode::Parametric5, 30.0);
        let mid_db = eval_total_mag_db(&cfg, EqPanelMode::Parametric5, 1000.0);
        let high_db = eval_total_mag_db(&cfg, EqPanelMode::Parametric5, 16_000.0);
        assert!(
            low_db < mid_db - 6.0,
            "slope {slope:?}: low {low_db} vs mid {mid_db}"
        );
        assert!(
            high_db < mid_db - 6.0,
            "slope {slope:?}: high {high_db} vs mid {mid_db}"
        );
    }
}

#[test]
fn semver_total_order_axioms() {
    let versions = [
        "0.0.1",
        "0.1.0-alpha",
        "0.1.0-alpha.1",
        "0.1.0-beta",
        "0.1.0",
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.0+build.1",
        "1.4.99",
        "1.5.0",
        "1.5.7",
        "2.0.0-t000",
        "2.0.0-t009",
        "2.0.0-t010",
        "2.0.0",
        "2.0.1",
        "10.0.0",
    ];
    for &a in &versions {
        assert_eq!(
            compare_semver_str(a, a),
            Some(Ordering::Equal),
            "reflexive {a}"
        );
        for &b in &versions {
            let ab = compare_semver_str(a, b).expect("valid semver");
            let ba = compare_semver_str(b, a).expect("valid semver");
            assert_eq!(ab, ba.reverse(), "antisymmetric {a} vs {b}");
            for &c in &versions {
                let bc = compare_semver_str(b, c).expect("valid semver");
                let ac = compare_semver_str(a, c).expect("valid semver");
                if ab == Ordering::Less && bc == Ordering::Less {
                    assert_eq!(ac, Ordering::Less, "transitive {a} < {b} < {c}");
                }
            }
        }
    }
    assert_eq!(
        compare_semver_str("1.0.0", "1.0.0+build.1"),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_semver_str("2.0.0-t010", "2.0.0"),
        Some(Ordering::Less)
    );
}

#[test]
fn streaming_sha256_matches_fips_vectors_and_all_block_boundaries() {
    let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex(sha256_bytes(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(sha256_bytes(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(sha256_bytes(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    // 55, 56, 63, 64, 119, 120, 128 byte padding edge cases: distinct inputs -> distinct digests.
    let mut seen = std::collections::HashSet::new();
    for len in 0..=140usize {
        let buf: Vec<u8> = (0..len).map(|i| (i * 31 + 7) as u8).collect();
        assert!(seen.insert(sha256_bytes(&buf)), "collision at len {len}");
    }
}

#[test]
fn write_atomic_does_not_collide_on_shared_stem() {
    let dir = std::env::temp_dir().join(format!("openrig_atomic_inv_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p1 = dir.join("preset.json");
    let p2 = dir.join("preset.bin");
    write_atomic(&p1, b"json-payload").unwrap();
    write_atomic(&p2, b"bin-payload").unwrap();
    assert_eq!(std::fs::read(&p1).unwrap(), b"json-payload");
    assert_eq!(std::fs::read(&p2).unwrap(), b"bin-payload");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Rule 4: Hardware-agnostic core boundary -------------------------------------------------

const FORBIDDEN_HW_TOKENS: &[&str] = &[
    "tonex",
    "txpreset",
    "txsetlist",
    "txbackup",
    "pod_hd",
    "pod-hd",
    "pod hd",
    "line 6",
    "ik multimedia",
    "ik129",
    "pod-tone3000",
];

/// Tight baseline of pre-existing hardware references in `core/crates/` production code and
/// package names, keyed by exact occurrence count per `(relative_path, token)`. Any new occurrence
/// (even inside an already-allowlisted file) fails; any fixed entry must be decremented/removed.
const LEGACY_HW_ALLOWLIST: &[(&str, &str, usize)] = &[
    ("crates/openrig-audio/src/types.rs", "line 6", 2),
    ("crates/openrig-audio/src/types.rs", "pod hd", 9),
    ("crates/openrig-audio/src/types.rs", "pod_hd", 1),
    ("crates/openrig-audio/src/types.rs", "tonex", 5),
    ("crates/openrig-core/src/rig_app/inspector.rs", "pod hd", 1),
    ("crates/openrig-core/src/rig_app/inspector.rs", "tonex", 1),
    ("crates/openrig-core/src/rig_app/mod.rs", "tonex", 6),
    ("crates/openrig-core/src/rig_app/mod.rs", "txbackup", 3),
    ("crates/openrig-core/src/rig_app/mod.rs", "txpreset", 2),
    ("crates/openrig-core/src/rig_app/mod.rs", "txsetlist", 2),
    ("crates/openrig-core/src/rig_app/sidebar.rs", "txbackup", 1),
    ("crates/openrig-core/src/rig_app/sidebar.rs", "txpreset", 1),
    ("crates/openrig-core/src/rig_app/sidebar.rs", "txsetlist", 1),
    ("crates/pod-tone3000/Cargo.toml", "pod-tone3000", 1),
];

fn walk_rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name != "vendor" && name != "target" {
                walk_rs_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") && name != "tests.rs" {
            out.push(path);
        }
    }
}

/// Extracts non-comment, non-`#[cfg(test)]` Rust production source for hardware-token scanning.
fn extract_production_rust(src: &str) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n);
    let mut i = 0usize;
    let mut skip_next_item = false;
    let mut skipping_braced_depth: Option<usize> = None;
    let mut skipping_semi = false;
    let mut brace_depth = 0usize;

    while i < n {
        // Line comment
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            out.push('\n');
            if i < n {
                i += 1;
            }
            continue;
        }
        // Nested block comment
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            let mut depth = 1usize;
            i += 2;
            while i < n && depth > 0 {
                if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < n && b[i] == b'*' && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if b[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        // Raw string literal: r"..." / r#"..."# / br"..." / br#"..."#
        let raw_prefix = if i + 1 < n && (b[i] == b'r' || b[i] == b'R') && (b[i + 1] == b'"' || b[i + 1] == b'#') {
            Some(1)
        } else if i + 2 < n && b[i] == b'b' && b[i + 1] == b'r' && (b[i + 2] == b'"' || b[i + 2] == b'#') {
            Some(2)
        } else {
            None
        };
        if let Some(p) = raw_prefix {
            let mut hashes = 0usize;
            let mut j = i + p;
            while j < n && b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < n && b[j] == b'"' {
                let start = i;
                j += 1;
                while j < n {
                    if b[j] == b'"' {
                        let mut k = j + 1;
                        let mut matched = 0usize;
                        while matched < hashes && k < n && b[k] == b'#' {
                            matched += 1;
                            k += 1;
                        }
                        if matched == hashes {
                            j = k;
                            break;
                        }
                    }
                    j += 1;
                }
                if skipping_braced_depth.is_none() && !skipping_semi {
                    out.push_str(&src[start..j]);
                }
                i = j;
                continue;
            }
        }
        // Byte char literal b'...' or char literal '...' (distinguishing from lifetimes like 'a).
        if i + 2 < n && b[i] == b'b' && b[i + 1] == b'\'' {
            let start = i;
            i += 2;
            if i < n && b[i] == b'\\' {
                i += 1;
                while i < n && b[i] != b'\'' {
                    i += if b[i] == b'\\' && i + 1 < n { 2 } else { 1 };
                }
            } else if i < n {
                i += 1;
            }
            if i < n && b[i] == b'\'' {
                i += 1;
            }
            if skipping_braced_depth.is_none() && !skipping_semi {
                out.push_str(&src[start..i]);
            }
            continue;
        }
        if b[i] == b'\'' && i + 1 < n {
            if b[i + 1] == b'\\' {
                let start = i;
                i += 2;
                while i < n && b[i] != b'\'' {
                    i += if b[i] == b'\\' && i + 1 < n { 2 } else { 1 };
                }
                if i < n && b[i] == b'\'' {
                    i += 1;
                }
                if skipping_braced_depth.is_none() && !skipping_semi {
                    out.push_str(&src[start..i]);
                }
                continue;
            } else if let Some(ch) = src[i + 1..].chars().next() {
                let after = i + 1 + ch.len_utf8();
                if after < n && b[after] == b'\'' {
                    if skipping_braced_depth.is_none() && !skipping_semi {
                        out.push_str(&src[i..=after]);
                    }
                    i = after + 1;
                    continue;
                }
            }
        }
        // Normal or byte string literal
        if b[i] == b'"' || (i + 1 < n && b[i] == b'b' && b[i + 1] == b'"') {
            let start = i;
            i += if b[i] == b'b' { 2 } else { 1 };
            while i < n {
                if b[i] == b'\\' && i + 1 < n {
                    i += 2;
                } else if b[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            if skipping_braced_depth.is_none() && !skipping_semi {
                out.push_str(&src[start..i]);
            }
            continue;
        }
        // Attribute: check for #[cfg(test)]
        if i + 1 < n && b[i] == b'#' && b[i + 1] == b'[' && skipping_braced_depth.is_none() && !skipping_semi {
            let start = i;
            let mut attr_depth = 1usize;
            i += 2;
            while i < n && attr_depth > 0 {
                if b[i] == b'[' {
                    attr_depth += 1;
                } else if b[i] == b']' {
                    attr_depth -= 1;
                }
                i += 1;
            }
            let attr: String = src[start..i].chars().filter(|c| !c.is_whitespace()).collect();
            if attr == "#[cfg(test)]" {
                skip_next_item = true;
            } else {
                out.push_str(&src[start..i]);
            }
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        if skip_next_item {
            if ch == '{' {
                skipping_braced_depth = Some(brace_depth);
                brace_depth += 1;
                skip_next_item = false;
            } else if ch == ';' {
                skipping_semi = false;
                skip_next_item = false;
            }
            i += ch_len;
            continue;
        }
        if let Some(target_depth) = skipping_braced_depth {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth = brace_depth.saturating_sub(1);
                if brace_depth == target_depth {
                    skipping_braced_depth = None;
                }
            }
            i += ch_len;
            continue;
        }
        if ch == '{' {
            brace_depth += 1;
        } else if ch == '}' {
            brace_depth = brace_depth.saturating_sub(1);
        }
        out.push(ch);
        i += ch_len;
    }
    out
}

fn toml_package_name(toml_src: &str) -> Option<String> {
    let mut in_package = false;
    for raw in toml_src.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[package]";
            continue;
        }
        if in_package {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "name" {
                    return Some(v.trim().trim_matches('"').to_string());
                }
            }
        }
    }
    None
}

#[test]
fn core_remains_hardware_agnostic_outside_baseline_allowlist() {
    use std::collections::BTreeMap;

    let core_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("core workspace root");
    let crates_dir = core_root.join("crates");

    let mut found: BTreeMap<(String, String), usize> = BTreeMap::new();
    for entry in std::fs::read_dir(&crates_dir).expect("read core/crates").flatten() {
        let crate_path = entry.path();
        if !crate_path.is_dir() {
            continue;
        }
        let crate_name = entry.file_name();
        if crate_name == "vendor" || crate_name == "target" {
            continue;
        }

        let toml_path = crate_path.join("Cargo.toml");
        if let Ok(toml_src) = std::fs::read_to_string(&toml_path) {
            if let Some(pkg_name) = toml_package_name(&toml_src) {
                let lower = pkg_name.to_ascii_lowercase();
                let rel = toml_path
                    .strip_prefix(&core_root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                for &tok in FORBIDDEN_HW_TOKENS {
                    let count = lower.matches(tok).count();
                    if count > 0 {
                        *found.entry((rel.clone(), tok.to_string())).or_default() += count;
                    }
                }
            }
        }

        let src_dir = crate_path.join("src");
        let mut rs_files = Vec::new();
        walk_rs_files(&src_dir, &mut rs_files);
        for rs_path in rs_files {
            let src = std::fs::read_to_string(&rs_path)
                .unwrap_or_else(|e| panic!("reading {}: {e}", rs_path.display()));
            let prod = extract_production_rust(&src).to_ascii_lowercase();
            let rel = rs_path
                .strip_prefix(&core_root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            for &tok in FORBIDDEN_HW_TOKENS {
                let count = prod.matches(tok).count();
                if count > 0 {
                    *found.entry((rel.clone(), tok.to_string())).or_default() += count;
                }
            }
        }
    }

    let allowlist: BTreeMap<(String, String), usize> = LEGACY_HW_ALLOWLIST
        .iter()
        .map(|&(p, t, n)| ((p.to_string(), t.to_string()), n))
        .collect();

    let mut unexpected = Vec::new();
    let mut stale = Vec::new();
    for (k, &n) in &found {
        let allowed = allowlist.get(k).copied().unwrap_or(0);
        if n > allowed {
            unexpected.push((k, n, allowed));
        }
    }
    for (k, &allowed) in &allowlist {
        let n = found.get(k).copied().unwrap_or(0);
        if n < allowed {
            stale.push((k, n, allowed));
        }
    }
    assert!(
        unexpected.is_empty(),
        "New hardware-specific token(s) detected in core/ (AGENTS.md Rule 4): {unexpected:#?}"
    );
    assert!(
        stale.is_empty(),
        "Stale LEGACY_HW_ALLOWLIST counts in invariants.rs (lower or remove fixed items): {stale:#?}"
    );
}
