use super::backdrop::{ID_TAB0, ID_THUMB0};
use super::message::{ID_BODY, ID_COMMAND0, ID_EMPTY, ID_FREE0, ID_NAME, ID_SUB0};
use super::picker::ID_PICK;
use super::place::{self, ID_ICON0, ID_ONOFF0, ID_ORDER_DOWN, ID_POS, ID_SWITCH};
use super::store::{ID_CLEAR, ID_CMD0, ID_OUT0, ID_OUTPUT, ID_SLOT0};
use super::text::{Edit, Text};
use super::*;
use crate::picture::IndexMap;
use crate::screens::testkit::{msg, pic_solid, strip_pic, vm_after, Rig};

const LAYOUT: &str = r#"{
    main_menu: {
        setting_bgv: { name:"m", max_state:4, pos:[30, 0] }
        bg_select: { name:"m", max_state:4, pos:[0, 0] }
        setting_bu: { name:"m", max_state:4, pos:[10, 0] }
        edit_message: { name:"m", max_state:4, pos:[20, 0] }
        data_store: { name:"m", max_state:4, pos:[40, 0] }
        back_to_thumbs: { name:"b", max_state:3, pos:[90, 0] }
    }
    bg_select: {
        base: "base"
        page_select: [ [ { name:"t", max_state:4, pos:[0, 20] } ], [ { name:"t", max_state:4, pos:[0, 30] } ] ]
        thumb_pos: [ [40, 20], [80, 20] ]
    }
    setting_bu: {
        buttons: {
            order_up: { name:"o", max_state:3, pos:[0, 40] }
            order_down: { name:"o", max_state:3, pos:[20, 40] }
            on_off_button: { name:"sw", max_state:4, pos:[0, 6] }
            switch: { name:"sw", max_state:3 }
        }
        pos_region: [0, 74, 99, 5]
        switchs: [
            { pos:[0, 10], space:[10, 0], repeat_x:2 }
            { pos:[20, 10], space:[10, 0], repeat_x:2 }
            { pos:[0, 16], space:[10, 0], repeat_x:7 }
            { pos:[0, 22], space:[10, 0], repeat_x:11 }
            { pos:[40, 10], space:[10, 0], repeat_x:5 }
            { pos:[60, 10], space:[10, 0], repeat_x:3 }
        ]
        pose_signature: "ab"
        view_signature: "fu"
        characters: [
            { icon:{ name:"i", max_state:3, pos:[0, 50] } info:{ wear:[1, 2, 3], under_wear:2, face:[ [1, 2], [3] ] } }
            { icon:{ name:"i", max_state:3, pos:[20, 50] } info:{ wear:[1], under_wear:1, face:[ [1], [1] ] } }
        ]
    }
    edit_message: {
        sub_menu: [ { name:"m", max_state:4, pos:[60, 10] } { name:"m", max_state:4, pos:[60, 20] } ]
        edit_command: {
            fontsize: { name:"sw", max_state:3 }
            fontcolor: { name:"sw", max_state:3 }
            typesetting: { name:"sw", max_state:3 }
            balloon: { name:"sw", max_state:3 }
            delete: { name:"sw", max_state:3 }
        }
        color_picker: {
            base: "cb"
            hit: "hit"
            target: [ [0, 0], [5, 0] ]
            close: { name:"b", max_state:2, pos:[0, 0] }
            color_bar: [
                { bar:{ name:"bar", pos:[0, 0] } }
                { bar:{ name:"bar", pos:[0, 0] } }
                { bar:{ name:"bar", pos:[0, 0] } }
                { bar:{ name:"bar", pos:[0, 0] } }
            ]
        }
    }
    data_store: {
        base: "base"
        komaban: "koma"
        edit_command: {
            base: { name:"cb" }
            save: { name:"c", max_state:3 }
            load: { name:"c", max_state:3 }
            toslot: { name:"c", max_state:3 }
            output: { name:"o", max_state:3, pos:[0, 70] }
            clear: { name:"o", max_state:3, pos:[20, 70] }
        }
        thumb_pos: [ [40, 20], [60, 20], [40, 40], [60, 40] ]
        slot_pos: [ [0, 20], [0, 32], [0, 44], [0, 56] ]
    }
}"#;

const CFG: &str = "[museum phase - bu]\n[main window]\nbg signature = bg[0-9]{2}a[a-z]\n\
    sfx bg = (bg[0-9]{2})a([a-z]),$1b$2\n\
    [message window]\nbase pos = 0, 0\nname = 10, 50, 40, 6\ntext = 10, 60, 80, 15\n\
    [bustup setting]\nmax strip = 3\nch1 max wear no = 3\nch1 displayed wear = 1, 2\n\
    ch1 nude = 0\nch2 max wear no = 1\nch2 displayed wear = 1\nch2 nude = 0\n";

fn rig(dir: &str) -> Rig {
    let mut r = Rig::new(vm_after(&[msg("x")], &[]), CFG, (100, 80));
    r.options.dress = crate::dress::DressState::from_cfg(r.cfg.as_ref());
    r.assets.add_script("museum_buex_layout", LAYOUT);
    for (n, f) in [("m", 4), ("t", 4), ("i", 3), ("sw", 4)] {
        r.assets.add(n, strip_pic(8, 5, f));
    }
    r.assets.add("b", strip_pic(8, 5, 3));
    r.assets.add("c", strip_pic(18, 4, 3));
    r.assets.add("o", strip_pic(10, 5, 3));
    r.assets.add("bar", pic_solid(11, 4, [1, 2, 3, 255]));
    r.assets.add("base", pic_solid(100, 80, [0, 0, 0, 0]));
    r.assets.add("koma", pic_solid(2, 2, [9, 9, 9, 255]));
    r.assets.add("cb", pic_solid(20, 14, [9, 9, 9, 255]));
    r.assets.add("bg01aa", pic_solid(100, 80, [200, 0, 0, 255]));
    r.assets.add("bg01ba", pic_solid(100, 80, [150, 0, 0, 255]));
    r.assets.add("bg02aa", pic_solid(100, 80, [0, 200, 0, 255]));
    r.assets.index_maps.insert(
        "hit".into(),
        IndexMap {
            width: 3,
            height: 1,
            idx: vec![1, 100, 125],
        },
    );
    // Character 1: outfit 1 has both poses at every stage, outfit 2 only
    // pose a with the second underwear at stage 2.
    let mut bodies = Vec::new();
    for stage in 0..3 {
        bodies.push(format!("bu01f{stage}011a"));
        bodies.push(format!("bu01f{stage}011b"));
    }
    bodies.extend(["bu01f2022a".into(), "bu02f0011a".into()]);
    for (i, b) in bodies.iter().enumerate() {
        r.assets
            .add(b, pic_solid(10, 80, [0, 0, 100 + i as u8, 255]));
    }
    if !dir.is_empty() {
        let d = std::env::temp_dir().join(format!("bsxx-bu-{dir}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        r.options.save_dir = Some(d);
    }
    r
}

/// The red, green and blue of a pixel of the scene.
fn pixel(room: &BuRoom, x: usize, y: usize) -> [u8; 3] {
    let c = room.scene(None, u32::MAX, [0; 4]);
    let o = (y * 100 + x) * 4;
    [c.rgba[o], c.rgba[o + 1], c.rgba[o + 2]]
}

fn name(room: &BuRoom) -> String {
    room.place.picture_name(&room.dress, 0)
}

fn sw(row: usize, i: usize) -> u32 {
    ID_SWITCH * (row as u32 + 1) + i as u32
}

#[test]
fn opens_on_the_placement_and_showing_a_character_blurs_the_backdrop() {
    let mut r = rig("");
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    assert!(room.modal());
    assert_eq!(room.sub(), Sub::Characters as usize);
    assert!(pixel(&room, 2, 2)[0] > 190);
    assert_eq!(room.hit(2, 52), Some(ID_ICON0));
    room.click(&mut ctx, ID_ICON0);
    assert_eq!(room.place.selected, Some(0));
    assert_eq!(name(&room), "bu01f0011a01");
    assert!((140..160).contains(&pixel(&room, 2, 2)[0]));
    // In the middle of the screen.
    assert!(pixel(&room, 50, 2)[2] > 90);
    // The show switch hides it again, and so does the chosen icon.
    room.click(&mut ctx, ID_ONOFF0);
    assert!(!room.place.chars[0].shown() && room.place.selected.is_none());
    assert!(pixel(&room, 2, 2)[0] > 190);
    room.click(&mut ctx, ID_ICON0);
    room.click(&mut ctx, ID_ICON0);
    assert!(!room.place.chars[0].shown());
}

#[test]
fn switches_choose_the_picture_and_are_off_without_one() {
    let mut r = rig("");
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_ICON0);
    let on = |room: &BuRoom, row, i| room.place.enabled(&room.dress, 0, row, i);
    // Outfit 3 was not seen; underwear 2 has no picture here.
    assert!(on(&room, place::OUTFIT, 1) && !on(&room, place::OUTFIT, 2));
    assert!(!on(&room, place::UNDER, 1) && on(&room, place::POSE, 1));
    assert_eq!(room.hit(12, 10), Some(sw(place::POSE, 1)));
    assert_eq!(room.hit(50, 10), None);
    room.click(&mut ctx, sw(place::POSE, 1));
    assert_eq!(name(&room), "bu01f0011b03");
    room.click(&mut ctx, sw(place::STAGE, 2));
    room.click(&mut ctx, sw(place::FACE, 0));
    assert_eq!(name(&room), "bu01f2011b03");
    // The new outfit has only pose a with underwear 2.
    room.click(&mut ctx, sw(place::OUTFIT, 1));
    assert_eq!(name(&room), "bu01f2022a01");
    assert!(!on(&room, place::POSE, 1));
}

#[test]
fn order_position_and_hidden_buttons() {
    let mut r = rig("");
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_ICON0 + 1);
    room.click(&mut ctx, ID_ICON0);
    // Place 0 is in front.
    let front = pixel(&room, 50, 2);
    room.click(&mut ctx, ID_ORDER_DOWN);
    assert_eq!(room.place.order, vec![1, 0]);
    assert_ne!(pixel(&room, 50, 2), front);
    assert_eq!(room.place.selected, Some(0));
    // Drag the chosen one along the strip.
    assert_eq!(room.hit(74, 75), Some(ID_POS));
    room.press(&mut ctx, 98, 75);
    room.click(&mut ctx, ID_POS);
    assert_eq!(room.place.chars[0].x, 1.0);
    room.pointer(&mut ctx, 0, 30, None);
    assert_eq!(room.place.chars[0].x, -1.0);
    room.release(&mut ctx);
    room.pointer(&mut ctx, 98, 30, None);
    assert_eq!(room.place.chars[0].x, -1.0);
    // The right button hides all buttons; the next click brings them back.
    assert!(room.back(&mut ctx));
    assert_eq!(room.hit(92, 2), None);
    room.press(&mut ctx, 92, 2);
    assert!(!room.finished());
    assert_eq!(room.hit(92, 2), Some(ID_BACK));
    room.click(&mut ctx, ID_BACK);
    assert!(room.finished());
}

#[test]
fn text_is_typed_split_and_wrapped_by_size() {
    let mut t = Text::new(0, 0, 0);
    t.insert("abあいう");
    assert_eq!(t.lines, vec![vec!['あ', 'い', 'う']]);
    t.edit(Edit::Left);
    t.edit(Edit::Enter);
    assert_eq!(t.lines, vec![vec!['あ', 'い'], vec!['う']]);
    t.edit(Edit::Backspace);
    assert_eq!((t.lines.len(), t.col, t.row), (1, 2, 0));
    t.edit(Edit::Delete);
    assert_eq!(t.lines[0], vec!['あ', 'い']);
    // Vertical writing turns the arrows.
    t.vertical = true;
    t.edit(Edit::Up);
    assert_eq!(t.col, 1);
    assert_eq!(t.cell_at(1, 2), (-52, 26));

    let mut r = rig("");
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_EDIT);
    // The body is open at once, with its caret.
    assert_eq!(room.text_area(), Some((10, 60, 27, 20)));
    room.text(&mut ctx, &"あ".repeat(80));
    let lens = |room: &BuRoom| room.msg.body.lines.iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(lens(&room), vec![25, 25, 25]);
    room.click(&mut ctx, ID_COMMAND0);
    assert_eq!((room.msg.size, room.msg.body.cw), (1, 39));
    assert_eq!(lens(&room), vec![16, 9]);
    room.click(&mut ctx, ID_COMMAND0);
    assert_eq!((room.msg.size, room.msg.body.cw), (-1, 19));
    // The name keeps one line of 25.
    room.click(&mut ctx, ID_NAME);
    room.text(&mut ctx, &"い".repeat(30));
    assert!(room.key(&mut ctx, KeyCode::Enter));
    assert_eq!(
        (room.msg.name.lines.len(), room.msg.name.lines[0].len()),
        (1, 25)
    );
    assert_eq!(room.hit(15, 62), Some(ID_BODY));
    room.click(&mut ctx, ID_COMMAND0 + 4);
    assert!(room.msg.name.is_empty() && room.msg.body.is_empty());
}

#[test]
fn free_messages_are_made_moved_removed_and_coloured() {
    let mut r = rig("");
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_EDIT);
    room.click(&mut ctx, ID_SUB0 + 1);
    assert_eq!(room.text_area(), None);
    room.press(&mut ctx, 30, 30);
    assert_eq!(room.hit(30, 30), Some(ID_EMPTY));
    room.click(&mut ctx, ID_EMPTY);
    room.text(&mut ctx, "あい");
    assert_eq!(room.msg.free[0].text.bounds(), (30, 30, 52, 26));
    assert_eq!(room.hit(31, 31), Some(ID_FREE0));
    // A balloon is the box grown by 8, under the text.
    room.click(&mut ctx, ID_COMMAND0 + 3);
    assert!(pixel(&room, 30, 23).iter().all(|&v| v > 250));
    assert!(pixel(&room, 30, 20)[0] < 255);
    // A press on the current message drags it.
    room.press(&mut ctx, 31, 31);
    room.click(&mut ctx, ID_FREE0);
    room.pointer(&mut ctx, 36, 33, None);
    room.release(&mut ctx);
    assert_eq!((room.msg.free[0].text.x, room.msg.free[0].text.y), (35, 32));
    // The picker: the edge target, then the red bar, then close.
    room.click(&mut ctx, ID_COMMAND0 + 1);
    assert_eq!(room.picker_hit(36, 60), None);
    let at = room.msg.picker.at.unwrap();
    assert_eq!(room.hit(at.0, at.1), Some(ID_PICK + 1));
    room.click(&mut ctx, ID_PICK + 1);
    room.press(&mut ctx, at.0 + 5, at.1);
    room.click(&mut ctx, ID_PICK + 100);
    room.release(&mut ctx);
    assert_eq!(room.msg.free[0].edge, 0xff7f_0000);
    room.click(&mut ctx, ID_PICK + 3);
    assert_eq!(room.msg.free[0].edge, 0xffff_0000);
    room.click(&mut ctx, ID_PICK + 125);
    assert!(!room.picker_open());
    // A second, empty message goes when another one is chosen.
    room.press(&mut ctx, 5, 70);
    room.click(&mut ctx, ID_EMPTY);
    assert_eq!(room.msg.free.len(), 2);
    room.click(&mut ctx, ID_FREE0);
    assert_eq!(room.msg.free.len(), 1);
    room.click(&mut ctx, ID_COMMAND0 + 4);
    assert!(room.msg.free.is_empty());
}

#[test]
fn the_data_store_keeps_the_arrangement_with_its_texts() {
    let mut r = rig("store");
    let dir = r.options.save_dir.clone().unwrap();
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_BG);
    assert_eq!(room.hit(5, 22), Some(ID_TAB0));
    room.click(&mut ctx, ID_THUMB0 + 1);
    room.click(&mut ctx, ID_BU);
    room.click(&mut ctx, ID_ICON0);
    room.press(&mut ctx, 74, 75);
    room.click(&mut ctx, ID_POS);
    room.release(&mut ctx);
    let x = room.place.chars[0].x;
    room.click(&mut ctx, ID_EDIT);
    room.text(&mut ctx, "あ");
    room.click(&mut ctx, ID_SUB0 + 1);
    room.press(&mut ctx, 30, 30);
    room.click(&mut ctx, ID_EMPTY);
    room.text(&mut ctx, "い");
    room.click(&mut ctx, ID_COMMAND0 + 2);
    room.click(&mut ctx, ID_DATA);
    room.click(&mut ctx, ID_SLOT0);
    let bytes = std::fs::read(dir.join("buex_ds00.dat")).unwrap();
    let len = room.store.thumb.0 as usize * room.store.thumb.1 as usize * 4;
    let file = bsxx_format::budata::BuStore::parse(&bytes, len).unwrap();
    assert_eq!(file.backdrop, [0, 0, 1, 0]);
    assert_eq!(file.characters[0].head, [1, 0, x.to_bits()]);
    assert_eq!(file.characters[1].head, [2, 2, 0]);
    assert_eq!(file.window_text[1].words, [26, 26, 10, 60, 1, 0, 0]);
    assert_eq!(file.free_messages[0].tail, [0xffff_ffff, 0xff00_0000]);
    assert_eq!(file.to_bytes(), bytes);
    // Change things, then load through the slot's menu.
    let mut other = BuRoom::open(&mut ctx).unwrap();
    other.click(&mut ctx, ID_DATA);
    other.click(&mut ctx, ID_SLOT0);
    assert_eq!(other.hit(41, 37), Some(ID_CMD0 + 1));
    other.click(&mut ctx, ID_CMD0 + 1);
    assert!(other.place.chars[0].shown());
    assert_eq!(other.place.chars[0].x, x);
    assert_eq!(other.back.current, [0, 0, 1, 0]);
    assert_eq!(other.msg.body.lines, vec![vec!['あ']]);
    assert!(other.msg.free[0].text.vertical);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn output_places_and_the_panels_of_the_picture() {
    let mut r = rig("output");
    let dir = r.options.save_dir.clone().unwrap();
    r.options.save_time = Some(0);
    r.options.utc_offset = Some(0);
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    // Four slots, each with its own backdrop or character.
    for k in 0..4 {
        room.click(&mut ctx, ID_BG);
        room.click(&mut ctx, ID_THUMB0 + k % 2);
        room.click(&mut ctx, ID_DATA);
        room.click(&mut ctx, ID_SLOT0 + k);
    }
    let set = |room: &mut BuRoom, ctx: &mut ScreenCtx, k| {
        room.click(ctx, ID_SLOT0 + k);
        room.click(ctx, ID_CMD0 + 2);
    };
    assert!(room.panels(&mut ctx).is_none());
    let red = |c: &Canvas, x: u32, y: u32| c.rgba[((y * c.width + x) * 4) as usize] > 100;
    set(&mut room, &mut ctx, 0);
    set(&mut room, &mut ctx, 1);
    let two = room.panels(&mut ctx).unwrap();
    assert_eq!((two.width, two.height), (100, 160));
    assert!(red(&two, 50, 10) && !red(&two, 50, 90));
    set(&mut room, &mut ctx, 3);
    assert_eq!(room.panels(&mut ctx).unwrap().height, 240);
    set(&mut room, &mut ctx, 2);
    let four = room.panels(&mut ctx).unwrap();
    assert_eq!((four.width, four.height), (200, 160));
    // Top right, bottom right, top left, bottom left.
    assert!(red(&four, 150, 10) && !red(&four, 150, 90));
    assert!(!red(&four, 50, 10) && red(&four, 50, 90));
    assert!((7..=9).contains(&four.rgba[0]) && four.rgba[2] < 10);
    room.click(&mut ctx, ID_OUTPUT);
    let file = std::fs::read(dir.join("buex700101_000000.jpg")).unwrap();
    assert_eq!(&file[..2], &[0xff, 0xd8]);
    // A click on a place takes it out; the clear button all of them.
    room.click(&mut ctx, ID_OUT0);
    assert_eq!(room.store.output, vec![1, 3, 2]);
    room.click(&mut ctx, ID_CLEAR);
    assert!(room.store.output.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_voice_setting_holds_the_voice_room_under_its_close_button() {
    let mut r = rig("");
    r.assets.add_script(
        "bgv_layout",
        r#"{ overlay_mode: { base:"base", close:{ name:"b", max_state:3, pos:[90, 40] } }
            characters: [ { signature:"01"
                view: { pos:[0, 50, 30, 10] interval:[0, 10] lines:2 }
                list: { "a":"v1" "b":"v2" } } ] }"#,
    );
    let mut ctx = r.ctx();
    let mut room = BuRoom::open(&mut ctx).unwrap();
    room.click(&mut ctx, ID_VOICE);
    assert_eq!(room.sub(), Sub::Voice as usize);
    assert_eq!(room.hit(92, 42), Some(ID_VOICE_CLOSE));
    assert_eq!(room.hit(92, 2), None);
    room.click(&mut ctx, ID_VOICE_CLOSE);
    assert_eq!(room.sub(), Sub::Characters as usize);
}
