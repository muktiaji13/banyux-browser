// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn locate_current_profile_bin(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test exe");
    exe.parent()
        .and_then(|d| d.parent())
        .expect("target profile dir")
        .join(name)
}

#[test]
fn desktop_entry_and_all_hicolor_icons_are_valid() {
    let root = workspace_root();
    let desktop = root.join("packaging/desktop/org.banyux.Browser.desktop");
    assert!(desktop.is_file(), "Missing org.banyux.Browser.desktop");
    let txt = fs::read_to_string(&desktop).expect("read desktop file");
    for needle in [
        "Type=Application",
        "Name=BANYUX Browser",
        "Exec=banyux-browser %U",
        "Icon=org.banyux.Browser",
        "x-scheme-handler/http",
        "x-scheme-handler/https",
        "text/html",
        "[Desktop Action new-private-window]",
    ] {
        assert!(txt.contains(needle), "Desktop entry missing '{needle}'");
    }

    if let Ok(out) = Command::new("desktop-file-validate").arg(&desktop).output() {
        assert!(
            out.status.success(),
            "desktop-file-validate failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let svg = root.join("resources/icons/hicolor/scalable/apps/org.banyux.Browser.svg");
    assert!(svg.is_file(), "Missing scalable SVG icon");
    let svg_txt = fs::read_to_string(&svg).expect("read svg");
    assert!(svg_txt.contains("<svg") && svg_txt.contains("</svg>"));

    for dim in [16u32, 24, 32, 48, 64, 128, 256, 512] {
        let png = root.join(format!(
            "resources/icons/hicolor/{dim}x{dim}/apps/org.banyux.Browser.png"
        ));
        assert!(png.is_file(), "Missing {dim}x{dim} PNG icon");
        let bytes = fs::read(&png).expect("read png");
        assert!(bytes.len() > 32, "PNG too small");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        assert_eq!((w, h), (dim, dim), "IHDR mismatch on {dim}x{dim} PNG");
    }
}

#[test]
fn apparmor_profile_packaging_scripts_and_ci_workflow_are_valid() {
    let root = workspace_root();

    let apparmor = root.join("packaging/apparmor/banyux-browser");
    assert!(
        apparmor.is_file(),
        "Missing Ubuntu 24.04 / BANYUX AppArmor profile"
    );
    let aa_txt = fs::read_to_string(&apparmor).expect("read apparmor profile");
    assert!(aa_txt.contains("abi <abi/4.0>,"));
    assert!(aa_txt.contains("/usr/lib/banyux-browser/banyux-browser-bin"));
    assert!(
        aa_txt.contains("/usr/lib/banyux-browser/banyux-browser-helper"),
        "AppArmor profile must also grant userns mediation to banyux-browser-helper zygote"
    );
    assert!(aa_txt.contains("userns,"));

    for rel in [
        "packaging/arch/PKGBUILD",
        "packaging/debian/control",
        "packaging/debian/copyright",
        "packaging/debian/postinst",
        "packaging/debian/postrm",
        "packaging/release/INSTALL.md",
        ".github/workflows/release.yml",
    ] {
        assert!(root.join(rel).is_file(), "Missing packaging file '{rel}'");
    }

    let workflow_txt =
        fs::read_to_string(root.join(".github/workflows/release.yml")).expect("read release.yml");
    assert!(
        workflow_txt.contains("ubuntu-24.04"),
        "Release workflow must build on ubuntu-24.04 (glibc 2.39) for BANYUX OS compatibility"
    );

    for script_rel in [
        "scripts/fetch-cef-runtime.sh",
        "scripts/install.sh",
        "scripts/uninstall.sh",
        "scripts/build-deb.sh",
        "scripts/build-release-assets.sh",
    ] {
        let p = root.join(script_rel);
        assert!(p.is_file(), "Missing script '{script_rel}'");
        let mode = fs::metadata(&p)
            .expect("script metadata")
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "Script '{script_rel}' must be executable");

        let check = Command::new("bash")
            .args(["-n", p.to_string_lossy().as_ref()])
            .output()
            .expect("bash -n");
        assert!(
            check.status.success(),
            "bash -n failed for '{script_rel}': {}",
            String::from_utf8_lossy(&check.stderr)
        );
    }

    // Verify clean install.sh & uninstall.sh round-trip into an isolated staging prefix
    let stage_prefix =
        std::env::temp_dir().join(format!("banyux_browser_s9_pkg_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_prefix);

    let bin_dir = locate_current_profile_bin("banyux-browser")
        .parent()
        .expect("bin dir")
        .to_path_buf();

    let inst = Command::new(root.join("scripts/install.sh"))
        .args([
            "--prefix",
            stage_prefix.to_string_lossy().as_ref(),
            "--bin-dir",
            bin_dir.to_string_lossy().as_ref(),
            "--skip-cef-copy",
        ])
        .output()
        .expect("run install.sh");
    assert!(
        inst.status.success(),
        "install.sh failed: {}",
        String::from_utf8_lossy(&inst.stderr)
    );
    assert!(stage_prefix.join("bin/banyux-browser").is_file());
    assert!(stage_prefix
        .join("lib/banyux-browser/banyux-browser-bin")
        .is_file());
    assert!(stage_prefix
        .join("lib/banyux-browser/banyux-browser-helper")
        .is_file());
    assert!(stage_prefix
        .join("share/applications/org.banyux.Browser.desktop")
        .is_file());

    // Simulate Arch PKGBUILD staging (`--prefix ${pkgdir}/usr`) and assert `.desktop` does NOT embed `${pkgdir}`
    let fake_pkgdir =
        std::env::temp_dir().join(format!("banyux_browser_s9_pkgdir_{}", std::process::id()));
    let _ = fs::remove_dir_all(&fake_pkgdir);
    let pkgdir_usr = fake_pkgdir.join("usr");
    let inst_pkg = Command::new(root.join("scripts/install.sh"))
        .args([
            "--prefix",
            pkgdir_usr.to_string_lossy().as_ref(),
            "--bin-dir",
            bin_dir.to_string_lossy().as_ref(),
            "--skip-cef-copy",
        ])
        .output()
        .expect("run install.sh for pkgdir/usr");
    assert!(inst_pkg.status.success());
    let staged_desktop =
        fs::read_to_string(pkgdir_usr.join("share/applications/org.banyux.Browser.desktop"))
            .expect("read staged desktop");
    assert!(
        !staged_desktop.contains(fake_pkgdir.to_string_lossy().as_ref()),
        "Staged PKGBUILD .desktop file leaked ${{pkgdir}} into Exec=/TryExec=: {staged_desktop}"
    );
    assert!(staged_desktop.contains("Exec=banyux-browser %U"));
    assert!(staged_desktop.contains("TryExec=banyux-browser"));
    let _ = fs::remove_dir_all(&fake_pkgdir);

    let pkgbuild_txt =
        fs::read_to_string(root.join("packaging/arch/PKGBUILD")).expect("read PKGBUILD");
    assert!(
        pkgbuild_txt.contains("if [[ -d \"${_cef_dir}/158.0.7/cef_linux_x86_64\" ]]"),
        "PKGBUILD must handle both parent and leaf CEF_PATH values"
    );

    let uninst = Command::new(root.join("scripts/uninstall.sh"))
        .args(["--prefix", stage_prefix.to_string_lossy().as_ref()])
        .output()
        .expect("run uninstall.sh");
    assert!(
        uninst.status.success(),
        "uninstall.sh failed: {}",
        String::from_utf8_lossy(&uninst.stderr)
    );
    assert!(!stage_prefix.join("bin/banyux-browser").exists());
    assert!(!stage_prefix.join("lib/banyux-browser").exists());

    let _ = fs::remove_dir_all(&stage_prefix);
}

#[test]
fn elf_runpath_zero_libcef_cli_and_release_binary_path_hygiene_hold() {
    let root = workspace_root();
    let cli_bin = locate_current_profile_bin("banyux-browser");
    let gui_bin = locate_current_profile_bin("banyux-browser-bin");
    let helper_bin = locate_current_profile_bin("banyux-browser-helper");

    for elf in [&gui_bin, &helper_bin] {
        let out = Command::new("readelf")
            .args(["-d", elf.to_string_lossy().as_ref()])
            .output()
            .expect("readelf -d");
        assert!(out.status.success());
        let txt = String::from_utf8_lossy(&out.stdout);
        assert!(
            txt.contains("$ORIGIN"),
            "Expected $ORIGIN DT_RUNPATH/DT_RPATH in {}: {txt}",
            elf.display()
        );
    }

    let cli_dyn = Command::new("readelf")
        .args(["-d", cli_bin.to_string_lossy().as_ref()])
        .output()
        .expect("readelf -d cli");
    let cli_txt = String::from_utf8_lossy(&cli_dyn.stdout);
    assert!(
        !cli_txt.contains("libcef.so"),
        "Top-level banyux-browser CLI dispatcher must not link libcef.so directly"
    );

    // If stripped release binaries have been built, verify zero host `/home/` path leakage
    let home_needle = b"/home/";
    for rel_name in [
        "banyux-browser",
        "banyux-browser-bin",
        "banyux-browser-helper",
    ] {
        let rel_bin = root.join("target/release").join(rel_name);
        if rel_bin.is_file() {
            let bytes = fs::read(&rel_bin).expect("read release binary");
            let leaked = bytes.windows(home_needle.len()).any(|w| w == home_needle);
            assert!(
                !leaked,
                "Release binary '{}' leaked a hardcoded /home/ path!",
                rel_bin.display()
            );
        }
    }
}

#[test]
fn complete_eleven_doc_suite_and_prominent_readme_requirements_exist() {
    let root = workspace_root();

    let readme = fs::read_to_string(root.join("README.md")).expect("read README.md");
    assert!(
        readme.contains("# ⚠️ REQUIREMENTS") || readme.contains("# ⚠️ REQUIREMENT"),
        "README.md must feature giant # ⚠️ REQUIREMENTS header near the top"
    );
    assert!(
        readme.contains("TUTORIAL PASANG") || readme.contains("INSTALL"),
        "README.md must feature prominent installation tutorial"
    );

    for root_doc in ["SECURITY.md", "CONTRIBUTING.md", "LICENSE"] {
        let p = root.join(root_doc);
        assert!(p.is_file(), "Missing root doc '{root_doc}'");
        assert!(fs::metadata(&p).expect("meta").len() >= 500);
    }

    let required_eleven_docs = [
        "docs/architecture.md",
        "docs/engine-integration.md",
        "docs/process-model.md",
        "docs/security-model.md",
        "docs/extension-support.md",
        "docs/permissions.md",
        "docs/profiles.md",
        "docs/storage.md",
        "docs/performance.md",
        "docs/chromium-update-policy.md",
        "docs/packaging.md",
    ];
    assert_eq!(required_eleven_docs.len(), 11);

    for doc_rel in required_eleven_docs {
        let p = root.join(doc_rel);
        assert!(
            p.is_file(),
            "Missing required documentation file '{doc_rel}'"
        );
        let content = fs::read_to_string(&p).expect("read doc");
        assert!(
            content.len() >= 800,
            "Documentation file '{doc_rel}' is too short ({} bytes)",
            content.len()
        );
    }
}

fn collect_repo_text_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || matches!(name, "target" | "firefox")
            || name.starts_with("firefox-")
        {
            continue;
        }
        if path.is_dir() {
            collect_repo_text_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn repository_contains_zero_em_dash_characters() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_repo_text_files(&root, &mut files);
    assert!(!files.is_empty());

    let em_dash = '\u{2014}';
    let html_named = concat!("&", "mdash;");
    let html_num = concat!("&#", "8212;");
    let mut offenders = Vec::new();
    for path in files {
        let Ok(txt) = fs::read_to_string(&path) else {
            continue;
        };
        if txt.contains(em_dash) || txt.contains(html_named) || txt.contains(html_num) {
            offenders.push(
                path.strip_prefix(&root)
                    .unwrap_or(&path)
                    .display()
                    .to_string(),
            );
        }
    }
    assert!(
        offenders.is_empty(),
        "Found forbidden em-dash characters in repository files: {offenders:?}"
    );
}
