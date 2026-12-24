use super::*;

fn fake_script(code: &[u8], inverted: bool) -> Script {
    let mut d = vec![0u8; 0xA8];
    d[..13].copy_from_slice(b"BSXScript 3.3");
    d[0x2C..0x30].copy_from_slice(&0xA8u32.to_le_bytes());
    d[0x30..0x34].copy_from_slice(&(code.len() as u32).to_le_bytes());
    for n in 0..7 {
        let at = 0x38 + 0x10 * n;
        d[at..at + 4].copy_from_slice(&0xA8u32.to_le_bytes());
        d[at + 8..at + 12].copy_from_slice(&0xA8u32.to_le_bytes());
    }
    d.extend_from_slice(code);
    if inverted {
        d.iter_mut().for_each(|b| *b = !*b);
    }
    Script::parse(d).unwrap()
}

#[test]
fn hash_of_tiny_script() {
    // md5("abc")
    let s = fake_script(b"abc", false);
    assert_eq!(&s.save_hash(), b"900150983cd24fb0d6963f7d28e17f72");
    // stored inverted: the engine hashes the bytes on disk, which are the
    // inverted ones
    let s = fake_script(b"abc", true);
    assert!(s.inverted);
    let flipped = fake_script(&[!b'a', !b'b', !b'c'], false);
    assert_eq!(s.save_hash(), flipped.save_hash());
    assert_eq!(&s.save_hash(), b"0f72de93dd55beb6b5c35718c1d9640f");
}

fn sample_common(g: SaveGeneration) -> CommonSave {
    CommonSave {
        generation: g,
        hash: *b"900150983cd24fb0d6963f7d28e17f72",
        last_slot: 7,
        slot_sort: 1,
        full_screen: 1,
        unknown_838: 0,
        wipe: 1,
        liquid: 2,
        text_speed: 0.5,
        auto_speed: 0.5,
        message_bg_color: 0x8000_0000,
        layer_actions: 0xFFFF_FFFF,
        switches: Vec::new(),
        option_flags: 0x8000_1dff,
        mode_bytes: [0; 4],
        bgm_selector: 0,
        option_types: vec![0, 0],
        costume_seen: vec![vec![1, 0, 1], vec![1, 1]],
        tables: None,
        unlock: None,
        choice_flags: vec![0; 5],
        read_flags: vec![0, 1, 1, 0, 1, 0, 0],
        globals: vec![-1],
        cg_seen: vec![1, 0, 1, 1],
        scene_seen: vec![0, 1, 1],
        lua: g.has_lua().then(|| LuaText::from_text("{}")),
        master_volume: 1.0,
        bgm_volume: 0.5,
        bgm_attenuated_volume: 0.5,
        se_volume: 0.75,
        bgs_volume: 0.75,
        voice_volume: 1.0,
        bgv_volume: 0.75,
        unknown_voice_68: -1,
        voice_map: vec![
            (['0' as u16, '1' as u16], 1.0, 1.0),
            (['0' as u16, '2' as u16], 0.5, 1.0),
        ],
        unknown_voice_70: [1.0, 1.0],
        window_flags: vec![1, 0, 1],
        museum: vec![vec![]; 10],
        flag_table: FlagTable::default(),
    }
}

#[test]
fn common_round_trip_per_generation() {
    for g in [
        SaveGeneration::G2014,
        SaveGeneration::G2020,
        SaveGeneration::G2022,
    ] {
        let c = sample_common(g);
        let bytes = c.write();
        let l = c.layout();
        let back = CommonSave::read(&bytes, &l).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.write(), bytes);
        // truncated and extended data are refused
        assert!(CommonSave::read(&bytes[..bytes.len() - 1], &l).is_err());
        let mut more = bytes.clone();
        more.push(0);
        assert!(CommonSave::read(&more, &l).is_err());
    }
}

#[test]
fn common_guess() {
    let c = sample_common(SaveGeneration::G2022);
    let l = CommonLayout::guess(&c.write()).unwrap();
    assert_eq!(l, c.layout());
    let c = sample_common(SaveGeneration::G2014);
    let l = CommonLayout::guess(&c.write()).unwrap();
    assert_eq!(l.generation, SaveGeneration::G2014);
    assert_eq!(l, c.layout());
}

#[test]
fn common_optional_blocks_round_trip() {
    let mut c = sample_common(SaveGeneration::G2022);
    c.tables = Some(vec![TableCells {
        columns: 2,
        rows: 1,
        values: vec![0.5, -3.0],
    }]);
    c.unlock = Some(vec![UnlockEntry {
        name: b"ending1".to_vec(),
        value: 9,
    }]);
    let bytes = c.write();
    let back = CommonSave::read(&bytes, &c.layout()).unwrap();
    assert_eq!(back, c);
    assert_eq!(back.write(), bytes);
}

#[test]
fn lua_text_shift_jis() {
    let l = LuaText::from_text("{[\"名\"]=1;}");
    assert!(!l.raw.is_ascii());
    assert_eq!(l.text(), "{[\"名\"]=1;}");
}

fn sample_base(size: [u32; 2]) -> ObjectBase {
    ObjectBase {
        x: 1,
        y: 2,
        x2: 3,
        y2: 4,
        delta_x: 0,
        delta_y: 0,
        src_left: 0,
        src_top: 0,
        cell_width: size[0],
        cell_height: size[1],
        frame: 0,
        frame_count: 1,
        blend: 2,
        alpha: 0xff,
        alpha_padding: [0xf5, 0x31, 0],
        scale: 1.0,
        rotation: [0.0, f32::from_bits(0x8000_0001), 0.5],
        unknown_94: 0,
        unknown_98: 7,
    }
}

fn sample_layers() -> LayerState {
    let obj = |kind, name: &str, extra| SlotObject {
        kind,
        visibility: 0,
        param1: 1,
        param2: 2,
        name: name.into(),
        name_units: name.encode_utf16().collect(),
        payload: ObjectPayload {
            base: sample_base([640, 480]),
            extra,
        },
    };
    LayerState {
        colour: ColourAdjust {
            enabled: 1,
            script: (0x2a, 0x267e_8080),
            background: (0, 0),
        },
        objects: vec![
            obj(1, "bg", None),
            obj(
                2,
                "reserved",
                Some(ObjectExtra::Anim {
                    script: String::new(),
                    script_units: vec![],
                    running: 0,
                    elapsed_ms: 5,
                    passes_left: 1,
                    last_frame: 2,
                    stop_frame: 0x7FFF_FFFF,
                    stop_state: 0xFFFF_FFFF,
                    pass_elapsed_ms: 5,
                }),
            ),
            obj(9, "custom", Some(ObjectExtra::Custom(0x1234_5678))),
            obj(3, "bu", None),
        ],
        windows: vec![
            WindowState {
                state: Some(1),
                extra: Vec::new()
            };
            3
        ],
        flag_words: [0, 0],
        flag_table: FlagTable::default(),
    }
}

fn sample_slot(g: SaveGeneration) -> SlotSave {
    let mut raw = vec![0u8; SLOT_INFO_LEN];
    put_wchars(&mut raw[0..0x20], "2023/08/15");
    put_wchars(&mut raw[0x20..0x40], "12:34:56");
    raw[0x40..0x44].copy_from_slice(&5u32.to_le_bytes());
    raw[0x48..0x4C].copy_from_slice(&u32::MAX.to_le_bytes());
    put_wchars(&mut raw[0x50..0x250], "こんにちは");
    // garbage after a NUL must survive
    raw[0x1A] = 0x7f;
    let mut ring = [-1i32; 50];
    ring[0] = 100;
    SlotSave {
        generation: g,
        hash: *b"900150983cd24fb0d6963f7d28e17f72",
        thumbnail: vec![1, 2, 3, 4, 5, 6, 7, 8],
        info: SlotInfo::decode(&raw),
        play_time: [1, 2, 3, 4, 5, 6, 7, 8, 9],
        ui_mode: 0,
        unknown_text: "ab".encode_utf16().collect(),
        unknown_byte: 1,
        counters: [0, 1, 2],
        costume_stage: vec![vec![0, 1], vec![1]],
        tables: None,
        vm: VmState {
            pc: 0x1234,
            sp: 2,
            stack: vec![0; 8],
            registers: vec![1, 2, 3],
            variables: vec![4, 5],
            last_message: 10,
            ring_start: 0,
            ring_write: 1,
            message_ring: ring,
            choices: vec![[7; 24]],
            select_operand: -1,
            label: g.has_label().then_some(3),
            pending: (0, 0),
        },
        lua: g.has_lua().then(|| LuaText::from_text("{}")),
        sync_messages: 2,
        bgm_index: -1,
        looping_se: vec![4, 5],
        looping_voices: vec![(['0' as u16, '1' as u16], 9)],
        pan_map: vec![],
        layers: Some(sample_layers()),
        raw_rest: Vec::new(),
    }
}

#[test]
fn slot_round_trip_per_generation() {
    for g in [
        SaveGeneration::G2014,
        SaveGeneration::G2020,
        SaveGeneration::G2022,
    ] {
        let s = sample_slot(g);
        let bytes = s.write();
        let back = SlotSave::read(&bytes, &s.layout()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.write(), bytes);
        assert_eq!(back.info.date, "2023/08/15");
        assert_eq!(back.info.text, "こんにちは");
        assert_eq!(back.thumbnail.len(), 8);
        let l = SlotLayout::guess(&bytes).unwrap();
        assert_eq!(SlotSave::read(&bytes, &l).unwrap().write(), bytes);
    }
}

#[test]
fn layers_decode_and_fall_back() {
    let s = sample_slot(SaveGeneration::G2022);
    let bytes = s.write();
    let back = SlotSave::read(&bytes, &s.layout()).unwrap();
    let l = back.layers.as_ref().unwrap();
    assert_eq!(l.objects.len(), 4);
    assert_eq!(
        l.objects[2].payload.extra,
        Some(ObjectExtra::Custom(0x1234_5678))
    );
    assert_eq!(l.windows.len(), 3);
    // a cut file keeps its bytes raw and still writes back the same
    let cut = &bytes[..bytes.len() - 3];
    let raw = SlotSave::read(cut, &s.layout()).unwrap();
    assert!(raw.layers.is_none());
    assert!(!raw.raw_rest.is_empty());
    assert_eq!(raw.write(), cut);
    // a non-empty flag table stays raw
    let mut s2 = s.clone();
    let l2 = s2.layers.as_mut().unwrap();
    l2.flag_table = FlagTable {
        count: 2,
        rest: vec![1, 0, 1],
    };
    let b2 = s2.write();
    assert_eq!(SlotSave::read(&b2, &s2.layout()).unwrap(), s2);
    // extra window
    let mut s3 = s.clone();
    let l3 = s3.layers.as_mut().unwrap();
    l3.windows[1].extra = vec![9];
    let b3 = s3.write();
    assert_eq!(SlotSave::read(&b3, &s3.layout()).unwrap(), s3);
}

#[test]
fn colour_adjust_bytes_and_choice_words() {
    let bytes: [u8; 17] = [
        1, 0, 0, 0, 0, 0, 0, 0, 0, 0x2a, 0, 0, 0, 0x80, 0x80, 0x7e, 0x26,
    ];
    let c = ColourAdjust::from_bytes(&bytes);
    assert_eq!(c.enabled, 1);
    assert_eq!(c.script, (0, 0));
    assert_eq!(c.background, (0x2a, 0x267e_8080));
    assert_eq!(c.to_bytes(), bytes);
    let raw = choice_bytes(&[-1, 3, -1, 7, 9, 0]);
    assert_eq!(choice_words(&raw), [-1, 3, -1, 7, 9, 0]);
    assert_eq!(&raw[..4], &[0xff; 4]);
}

#[test]
fn slot_info_edits_apply() {
    let mut s = sample_slot(SaveGeneration::G2022);
    s.info.date = "2024/01/02".into();
    s.info.register1 = 77;
    let back = SlotSave::read(&s.write(), &s.layout()).unwrap();
    assert_eq!(back.info.date, "2024/01/02");
    assert_eq!(back.info.register1, 77);
    assert_eq!(back.info.time, "12:34:56");
}

#[test]
fn slot_size_too_small() {
    let mut b = vec![b'0'; 32];
    b.extend_from_slice(&8u32.to_le_bytes());
    assert!(SlotSave::read(&b, &SlotLayout::new(SaveGeneration::G2022)).is_err());
}

fn dir_files(suffix: Option<&str>) -> Vec<std::path::PathBuf> {
    let Ok(dir) = std::env::var("BSXX_SAVE_DIR") else {
        return vec![];
    };
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            match suffix {
                Some(s) => n.ends_with(s),
                None => {
                    n.len() > 2
                        && n.starts_with("no")
                        && n[2..]
                            .trim_start_matches('-')
                            .chars()
                            .all(|c| c.is_ascii_digit())
                }
            }
        })
        .collect();
    v.sort();
    v
}

/// Real common.dat files in BSXX_SAVE_DIR (skipped when unset).
#[test]
fn real_common_files() {
    for p in dir_files(Some("common.dat")) {
        let data = std::fs::read(&p).unwrap();
        let l = CommonLayout::guess(&data).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        let c = CommonSave::read(&data, &l).unwrap();
        assert_eq!(c.write(), data, "{p:?}");
        eprintln!("{p:?}: {l:?}");
    }
}

/// Real slot files in BSXX_SAVE_DIR named no### (skipped when none).
#[test]
fn real_slot_files() {
    for p in dir_files(None) {
        let data = std::fs::read(&p).unwrap();
        let l = SlotLayout::guess(&data).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        let s = SlotSave::read(&data, &l).unwrap();
        assert_eq!(s.write(), data, "{p:?}");
        // every slot file seen so far decodes to the end
        let l = s.layers.as_ref().unwrap_or_else(|| panic!("{p:?}: layers"));
        assert!(s.raw_rest.is_empty());
        assert_eq!(l.windows.len(), 3);
        assert_eq!(l.flag_table.count, 0);
        if let Ok(sp) = std::env::var("BSXX_SAVE_SCRIPT") {
            let script = Script::parse(std::fs::read(sp).unwrap()).unwrap();
            assert_eq!(s.hash, script.save_hash(), "{p:?}");
        }
    }
}

/// Hash of real scripts: BSXX_SAVE_DIR/<name>.bsxx.dat next to
/// <name>_common.dat, when present.
#[test]
fn real_script_hashes() {
    for p in dir_files(Some("common.dat")) {
        let name = p
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace("common.dat", "bsxx.dat");
        let sp = p.with_file_name(name);
        if !sp.exists() {
            continue;
        }
        let script = Script::parse(std::fs::read(&sp).unwrap()).unwrap();
        let data = std::fs::read(&p).unwrap();
        assert_eq!(&data[..32], &script.save_hash());
    }
}

#[test]
fn museum_items_are_three_little_endian_words() {
    let mut c = sample_common(SaveGeneration::G2022);
    c.museum[1] = vec![
        MuseumItem {
            page: 3,
            index: 17,
            extra: 0,
        },
        MuseumItem {
            page: 0x0102_0304,
            index: 1,
            extra: 9,
        },
    ];
    let plain = sample_common(SaveGeneration::G2022).write();
    let bytes = c.write();
    // Two items of 12 bytes were added to the empty list.
    assert_eq!(bytes.len(), plain.len() + 24);
    let back = CommonSave::read(&bytes, &c.layout()).unwrap();
    assert_eq!(back, c);
    assert_eq!(back.write(), bytes);
    let at = bytes.windows(4).position(|w| w == [4, 3, 2, 1]).unwrap();
    // The first item's index and extra precede the second item's page.
    assert_eq!(
        &bytes[at - 8..at + 8],
        &[17, 0, 0, 0, 0, 0, 0, 0, 4, 3, 2, 1, 1, 0, 0, 0]
    );
}

#[test]
fn extra_window_forms_round_trip() {
    let base = sample_slot(SaveGeneration::G2014);
    let plain = base.write();
    // level form: state word and one level word
    let mut level = base.clone();
    let l = level.layers.as_mut().unwrap();
    l.windows.push(WindowState {
        state: Some(0),
        extra: vec![4],
    });
    let b = level.write();
    assert_eq!(b.len(), plain.len() + 8);
    let lay = level.layout();
    assert_eq!(lay.extra_window, Some(3));
    assert_eq!(lay.extra_kind, ExtraWindowKind::Level);
    assert_eq!(SlotSave::read(&b, &lay).unwrap(), level);
    // gauge form: state, then start and target per row (-1 = never set)
    let mut gauge = base.clone();
    let l = gauge.layers.as_mut().unwrap();
    l.windows.push(WindowState {
        state: Some(1),
        extra: vec![u32::MAX, 5, 20, 30],
    });
    let b = gauge.write();
    assert_eq!(b.len(), plain.len() + 4 + 16);
    let lay = gauge.layout();
    assert_eq!(lay.extra_kind, ExtraWindowKind::Gauge { rows: 2 });
    let back = SlotSave::read(&b, &lay).unwrap();
    assert_eq!(back, gauge);
    assert_eq!(back.write(), b);
    // gauge form without rows: the window writes nothing
    let mut none = base.clone();
    let l = none.layers.as_mut().unwrap();
    l.windows.push(WindowState {
        state: None,
        extra: Vec::new(),
    });
    let b = none.write();
    assert_eq!(b, plain);
    let lay = none.layout();
    assert_eq!(lay.extra_window, Some(3));
    assert_eq!(lay.extra_kind, ExtraWindowKind::Gauge { rows: 0 });
    let mut l4 = SlotLayout::new(SaveGeneration::G2014);
    l4.windows = 4;
    l4.extra_window = Some(3);
    l4.extra_kind = ExtraWindowKind::Gauge { rows: 0 };
    let back = SlotSave::read(&b, &l4).unwrap();
    assert_eq!(back, none);
    assert_eq!(back.write(), b);
    // the guessed layout still reads the plain file
    assert_eq!(SlotLayout::guess(&plain).unwrap().extra_window, None);
}

#[test]
fn layout_of_2012() {
    let tables = Some(vec![TableCells {
        columns: 1,
        rows: 2,
        values: vec![7.0, 0.25],
    }]);
    let mut c = sample_common(SaveGeneration::G2012);
    (c.option_flags, c.mode_bytes, c.bgm_selector) = (0, [0; 4], 0);
    c.switches = vec![1, 1, 0, 1, 0, 1, 1, 0, 1, 3];
    c.tables = tables.clone();
    c.window_flags = vec![0, 0, 0, 1, 1];
    let bytes = c.write();
    assert_eq!(CommonLayout::guess(&bytes).unwrap(), c.layout());
    assert_eq!(CommonSave::read(&bytes, &c.layout()).unwrap(), c);

    let mut s = sample_slot(SaveGeneration::G2012);
    s.info = SlotInfo::decode(&[0; SLOT_INFO_LEN_2012]);
    s.info.text = "こんにちは".into();
    s.play_time[6..].fill(0);
    s.tables = tables;
    let bytes = s.write();
    let l = SlotLayout::guess(&bytes).unwrap();
    assert_eq!(l, s.layout());
    let mut back = SlotSave::read(&bytes, &l).unwrap();
    assert_eq!(back.write(), bytes);
    assert_eq!(back.info.text, "こんにちは");
    s.info.raw.clone_from(&back.info.raw);
    assert_eq!(back, s);
    // Undecoded layers keep the colour bytes in place.
    let l = SlotLayout { windows: 0, ..l };
    back = SlotSave::read(&bytes, &l).unwrap();
    assert!(back.layers.is_none());
    assert_eq!(back.write(), bytes);
}
