use super::*;
use std::fs;
use tempfile::{TempDir, tempdir};

fn fresh(data: &[u8]) -> TempDir {
    let tmp = tempdir().unwrap();
    fs::write(tmp.path().join(CONFIG), data).unwrap();
    tmp
}

#[test]
fn reapply_is_zero_only_and_respects_bypass_and_foreign_changes() {
    let tmp = fresh(b"# before");
    let path = tmp.path().join(PROFILE);
    let cfg = tmp.path().join(CONFIG);
    let zero = Mix {
        drive_version: 4,
        ..Mix::default().tone(1)
    };
    let mut link = Apo::connect(tmp.path(), zero).unwrap();
    let config = fs::read(&cfg).unwrap();
    let curve = fs::read(&path).unwrap();
    link.apply_test_module(Mix { master: 48, ..zero }).unwrap();
    link.reapply_zero().unwrap();
    assert_eq!(link.current(), zero);
    assert_eq!(fs::read(&path).unwrap(), curve);
    link.reapply_zero().unwrap();
    assert_eq!(fs::read(&cfg).unwrap(), config);
    fs::write(&cfg, b"# foreign config").unwrap();
    assert!(link.reapply_zero().is_err());
    fs::write(&cfg, config).unwrap();
    fs::write(&path, b"# other profile").unwrap();
    assert!(link.reapply_zero().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"# other profile");
    fs::write(&path, curve).unwrap();
    link.bypass().unwrap();
    assert!(link.reapply_zero().is_err());
    assert!(!Apo::detect(tmp.path()).unwrap().unwrap().current().enabled);
}

#[test]
fn wpf_zero_profile_round_trips_and_all_drives_have_one_guard() {
    let zero = concat!(
        "# Sacred Equalizer: managed profile\r\n# Sacred Equalizer\r\n# Sacred Master 4\r\n",
        "Device: all\r\nStage: post-mix\r\nChannel: all\r\nPreamp: -13 dB\r\n",
        "GraphicEQ: 20 4; 31 4; 45 8.2; 63 12; 80 7.82; 100 3.91; 125 0; 160 0; 200 0; ",
        "250 0; 500 0; 1000 0; 2000 0; 4000 0; 8000 0; 16000 0\r\n",
        "# Controls: 1,1,0,0,4,12,0,0,0,0,0,0,0,0\r\n"
    );
    let m = profile::decode(zero.as_bytes()).unwrap();
    assert_eq!(profile::encode(m).unwrap(), zero.as_bytes());
    for dll in [crate::platform::WPF_MODULE, crate::platform::RUST_MODULE] {
        assert!(profile::active(m, dll).is_err());
        for master in 1..=48 {
            let next = Mix { master, ..m };
            let text = String::from_utf8(profile::active(next, dll).unwrap()).unwrap();
            assert_eq!(text.matches("VSTPlugin:").count(), 1);
            assert!(text.contains("Preamp: -13 dB\r\n"));
            assert_eq!(profile::decode(text.as_bytes()).unwrap(), next);
        }
    }
}

#[test]
fn held_attenuation_requires_an_exact_match_and_is_removed_on_bypass() {
    let tmp = fresh(b"# test");
    let mix = Mix {
        held_db: 16,
        ..Mix::default().tone(1)
    };
    let mut link = Apo::connect(tmp.path(), mix).unwrap();
    let target = tmp.path().join(PROFILE);
    let current = fs::read_to_string(&target).unwrap();
    assert_eq!(profile::decode(current.as_bytes()).unwrap(), mix);
    assert!(profile::decode(current.replace("16 dB", "15 dB").as_bytes()).is_err());
    assert!(profile::decode(current.replace("-27 dB", "+27 dB").as_bytes()).is_err());
    link.bypass().unwrap();
    assert_eq!(link.current().held_db, 0);
    let off = fs::read_to_string(&target).unwrap();
    assert!(off.lines().all(|l| l.starts_with('#')));
    assert!(!off.contains("attenuation"));
    assert!(files::notify(&target, current.as_bytes()).is_err());
}

#[test]
fn clean_install_connect_update_and_unlink() {
    let original = b"Preamp: -6 dB\r\nInclude: example.txt";
    let tmp = fresh(original);
    let dir = tmp.path();
    let config = dir.join(CONFIG);
    assert!(Apo::detect(dir).unwrap().is_none());
    let mut link = Apo::connect(
        dir,
        Mix {
            master: 48,
            ..Mix::default()
        },
    )
    .unwrap();
    assert_eq!(link.current().master, 0);
    let linked = fs::read(&config).unwrap();
    assert!(linked.starts_with(original));
    assert!(linked.ends_with(b" (added newline)\r\nInclude: SacredEqualizer.txt\r\n"));
    let next = Mix {
        bass: 3,
        ..link.current()
    };
    link.apply(next).unwrap();
    assert_eq!(fs::read(&config).unwrap(), linked);
    assert_eq!(Apo::connect(dir, Mix::default()).unwrap().current(), next);
    assert_eq!(Apo::detect(dir).unwrap().unwrap().current(), next);
    link.bypass().unwrap();
    assert!(
        fs::read_to_string(dir.join(PROFILE))
            .unwrap()
            .lines()
            .all(|l| l.starts_with('#'))
    );
    link.disconnect().unwrap();
    link.disconnect().unwrap();
    assert!(link.apply(next).is_err());
    assert_eq!(fs::read(&config).unwrap(), original);
    assert!(Apo::detect(dir).unwrap().is_none());
    let files = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 3);
    let backup = files
        .iter()
        .find(|path| path.extension().unwrap() == "bak")
        .unwrap();
    assert_eq!(fs::read(backup).unwrap(), original);
}

#[test]
fn reconnect_uses_new_controls_and_keeps_backups() {
    let tmp = fresh(b"");
    let dir = tmp.path();
    let mut first = Apo::connect(dir, Mix::default()).unwrap();
    first
        .apply_with(
            Mix {
                master: 48,
                drive_version: 4,
                ..Mix::default()
            },
            || Some(crate::platform::WPF_MODULE),
        )
        .unwrap();
    first.disconnect().unwrap();
    let second = Apo::connect(
        dir,
        Mix {
            master: 24,
            bass: 5,
            ..Mix::default()
        },
    )
    .unwrap();
    assert_eq!(second.current().master, 0);
    assert_eq!(second.current().bass, 5);
    assert!(
        !fs::read_to_string(dir.join(PROFILE))
            .unwrap()
            .contains("VSTPlugin:")
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 4);
}

#[test]
fn bom_newline_and_other_config_bytes_round_trip() {
    let unicode = "\u{feff}# Музыка 🎧\r\nInclude: other.txt";
    for bytes in [
        Vec::new(),
        b"# Before\r# End\r".to_vec(),
        b"# Include: SacredEqualizer.txt\n".to_vec(),
        b"\xef\xbb\xbf".to_vec(),
        unicode.as_bytes().to_vec(),
        unicode.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        unicode.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        unicode
            .chars()
            .map(u32::from)
            .flat_map(u32::to_be_bytes)
            .collect(),
        unicode
            .chars()
            .map(u32::from)
            .flat_map(u32::to_le_bytes)
            .collect(),
    ] {
        let connected = Config::parse(&bytes).unwrap().toggle();
        assert!(connected.starts_with(&bytes));
        let config = Config::parse(&connected).unwrap();
        assert!(config.linked());
        assert_eq!(config.toggle(), bytes);
    }
}

#[test]
fn reject_invalid_encoding_manual_includes_and_duplicates_before_writing() {
    let block = "# Sacred Equalizer: managed include\nInclude: SacredEqualizer.txt\n";
    for original in [
        b"# nul\0".as_slice(),
        b"\xef\xbb\xbf\xff",
        b"# \x80",
        b"\xff\xfe\x00",
        b"\xff\xfe\x00\xd8",
        b"\x00\x00\xfe\xff\x7f\xff\xff\xff",
        b"Include: SacredEqualizer.txt",
        b"  iNcluDe : \".\\SACREDEQUALIZER.txt\" # comment\r\n",
        b"Include: C:\\APO\\config\\SacredEqualizer.txt.   ",
        b"# Sacred Equalizer: managed include\r\nInclude: other.txt",
        block.repeat(2).as_bytes(),
        format!("{block}Include: sacredEqualizer.txt").as_bytes(),
        block.as_bytes(), // missing linked profile
    ] {
        let tmp = fresh(original);
        assert!(Apo::connect(tmp.path(), Mix::default()).is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        assert_eq!(fs::read(tmp.path().join(CONFIG)).unwrap(), original);
    }
}

#[test]
fn reject_unknown_profile_and_hard_links() {
    let tmp = fresh(b"# untouched");
    let dir = tmp.path();
    let target = dir.join(PROFILE);
    let valid = String::from_utf8(profile::encode(Mix::default()).unwrap()).unwrap();
    for text in [
        String::new(),
        "my own file".into(),
        format!("{valid}Preamp: 3 dB\r\n"),
        valid.replace("Preamp: 0", "Preamp: 15"),
        format!("{valid}{valid}"),
    ] {
        fs::write(&target, &text).unwrap();
        assert!(Apo::connect(dir, Mix::default()).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), text);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }
    fs::write(&target, valid).unwrap();
    fs::hard_link(&target, dir.join("other.txt")).unwrap();
    assert!(Apo::connect(dir, Mix::default()).is_err());
    assert_eq!(fs::read(dir.join(CONFIG)).unwrap(), b"# untouched");
}

#[test]
fn read_only_config_fails_before_creating_a_profile() {
    let tmp = fresh(b"Include: example.txt");
    let config = tmp.path().join(CONFIG);
    let original = config.metadata().unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&config, read_only).unwrap();
    let result = Apo::connect(tmp.path(), Mix::default());
    fs::set_permissions(&config, original).unwrap();
    assert!(result.is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    assert_eq!(fs::read(config).unwrap(), b"Include: example.txt");
}

#[test]
fn stale_link_never_overwrites_edits_even_on_bypass_or_unlink() {
    let tmp = fresh(b"# before");
    let dir = tmp.path();
    let config = dir.join(CONFIG);
    let target = dir.join(PROFILE);
    let mut link = Apo::connect(dir, Mix::default()).unwrap();
    let updated = fs::read_to_string(&config).unwrap() + "Include: after.txt\r\n";
    fs::write(&config, &updated).unwrap();
    assert!(link.apply(link.current()).is_err());
    assert!(link.bypass().is_err());
    assert!(link.disconnect().is_err());
    let mut refreshed = Apo::detect(dir).unwrap().unwrap();
    let old = fs::read(&target).unwrap();
    fs::write(&target, b"other editor").unwrap();
    assert!(refreshed.apply(refreshed.current()).is_err());
    assert!(refreshed.bypass().is_err());
    assert!(refreshed.disconnect().is_err());
    assert_eq!(fs::read(&target).unwrap(), b"other editor");
    assert_eq!(fs::read_to_string(&config).unwrap(), updated);
    fs::write(&target, old).unwrap();
    refreshed.disconnect().unwrap();
    assert_eq!(
        fs::read(&config).unwrap(),
        b"# before\r\nInclude: after.txt\r\n"
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
}

#[test]
fn v1_without_saved_settings_recovers_shelf_and_checks_every_point() {
    let tmp = fresh(b"# Sacred Equalizer: managed include\r\nInclude: SacredEqualizer.txt");
    let dir = tmp.path();
    let original = concat!(
        "# Sacred Equalizer: managed profile\r\n# Sacred Equalizer\r\n",
        "Device: all\r\nStage: post-mix\r\nChannel: all\r\nPreamp: -11 dB\r\n",
        "GraphicEQ: 20 10; 31 10; 45 9.9; 63 9.4; 80 8; 100 5.7; 125 3.2; 160 1.2; ",
        "200 0.3; 250 0; 500 0; 1000 0; 2000 0; 4000 0; 8000 0; 16000 0\r\n"
    );
    let target = dir.join(PROFILE);
    fs::write(&target, original.replace("45 9.9", "45 9.8")).unwrap();
    assert!(Apo::detect(dir).is_err());
    fs::write(&target, original).unwrap();
    let mut link = Apo::detect(dir).unwrap().unwrap();
    assert_eq!(
        link.current(),
        Mix {
            bass: 10,
            legacy_bass: true,
            ..Mix::default()
        }
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), original);
    link.bypass().unwrap();
    let reopened = Apo::detect(dir).unwrap().unwrap();
    assert!(reopened.current().legacy_bass);
    assert!(!reopened.current().enabled);
}

#[test]
fn only_v4_can_be_activated_and_legacy_boosts_require_reset() {
    let tmp = fresh(b"");
    let dir = tmp.path();
    let target = dir.join(PROFILE);
    let mix = Mix {
        drive_version: 4,
        master: 48,
        ..Mix::default()
    };
    let mut link = Apo::connect(dir, mix).unwrap();
    let zero = fs::read_to_string(&target).unwrap();
    assert!(!zero.contains("VSTPlugin:"));
    assert!(!link.needs_reset());
    assert!(
        link.apply_test_module(Mix {
            drive_version: 3,
            ..mix
        })
        .is_err()
    );
    assert!(link.apply_test_module(Mix { master: 49, ..mix }).is_err());
    assert!(link.apply_with(mix, || None).is_err());
    assert!(link.apply_with(mix, || Some("other.dll")).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), zero);
    link.apply_with(mix, || Some(crate::platform::RUST_MODULE))
        .unwrap();
    let rust = fs::read_to_string(&target).unwrap();
    assert!(rust.contains("SacredMaster4Rust.dll Drive 1\r\n"));
    assert!(Apo::detect(dir).unwrap().unwrap().needs_reset());
    link.bypass().unwrap();
    let off = fs::read_to_string(&target).unwrap();
    assert!(!off.contains("VSTPlugin:") && !off.contains("Rust.dll"));
    link.apply_with(mix, || Some(crate::platform::WPF_MODULE))
        .unwrap();
    let active = fs::read_to_string(&target).unwrap();
    assert!(active.contains("VSTPlugin: Library SacredMaster4.dll Drive 1\r\n"));
    let loaded = Apo::detect(dir).unwrap().unwrap();
    assert!(loaded.needs_reset());
    assert_eq!(loaded.current().master, 48);
    assert_eq!(fs::read_to_string(&target).unwrap(), active);
    fs::write(&target, active.replace("Drive 1", "Drive 0.5")).unwrap();
    assert!(Apo::detect(dir).is_err());
    fs::write(
        &target,
        active
            .replace("Master 4", "Master 2")
            .replace("Master4", "Master2"),
    )
    .unwrap();
    let mut legacy = Apo::detect(dir).unwrap().unwrap();
    assert!(legacy.needs_reset());
    assert_eq!(legacy.current().drive_version, 0);
    legacy.bypass().unwrap();
    assert!(!fs::read_to_string(&target).unwrap().contains("VSTPlugin:"));
    fs::write(
        &target,
        zero.replace(
            "# Controls:",
            "VSTPlugin: Library SacredMaster4.dll Drive 0\r\n# Controls:",
        ),
    )
    .unwrap();
    let mut old_zero = Apo::detect(dir).unwrap().unwrap();
    assert!(old_zero.needs_reset());
    old_zero.apply(old_zero.current()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), zero);
}
