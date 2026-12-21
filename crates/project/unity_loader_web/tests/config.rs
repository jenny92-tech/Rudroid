use rudroid_unity_web_config::decode;

#[test]
fn aliases_follow_sdl_precedence() {
    let doc = decode(r#"
[device]
displayWidth=960
displayHeight=720
[gpu]
renderScalePercent=75
[input.dpad_remap]
up="DPAD_Left"
left="dpdown"
[input.remap]
dpleft="KEYCODE_BUTTON_START"
select="BUTTON_X"
back="DPAD_RIGHT"
leftshoulder="BUTTON_A"
l1="BUTTON_Y"
a="BUTTON_B"
[legacy.bindings]
BUTTON_START="p"
BUTTON_Y="space"
BUTTON_B="enter"
"#).unwrap();
    assert_eq!((doc.width, doc.height, doc.sharp), (720,540,1));
    for (i, key) in [(0,"enter"), (5,"right"), (6,"space"), (7,"mouse1"), (8,"p"), (10,"down")] {
        assert_eq!(&doc.actions[i][..key.len()], key.as_bytes());
    }
}

#[test]
fn template_and_invalid_edits() {
    let input = include_str!("../config.toml");
    let doc = decode(input).unwrap();
    assert_eq!((doc.width, doc.height, doc.mouse, doc.sharp), (680,510,1,0));
    for (a,b) in [("680","0"),("true","'true'"),("aspect","bad"),("fps = 0","fps = -1"),("fps = 0","fps = 241")] {
        assert!(decode(&input.replace(a,b)).is_none());
    }
    assert!(decode(&format!("{input}\n# {}", "a".repeat(9000))).is_some());
}
