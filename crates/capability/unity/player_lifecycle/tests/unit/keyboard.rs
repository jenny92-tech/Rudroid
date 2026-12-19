use super::*;
use std::time::Duration;

fn tap(p:&mut Pad,k:Key){
    let now=Instant::now();
    p.event(k,true,now);
    p.event(k,false,now);
}
#[test]
fn temporary_pages_and_utf16_undo(){
    use Key::*;
    let now=Instant::now();
    let mut p=Pad::new(vec![],8,true,false);
    tap(&mut p,Direction(3));tap(&mut p,Direction(1));tap(&mut p,Pick);
    p.event(Symbols,true,now);tap(&mut p,Pick);
    p.event(Symbols,false,now);assert_eq!(p.frame().page,2);tap(&mut p,Symbols);assert_eq!(p.frame().focus,11);
    p.event(Digits,true,now);tap(&mut p,Pick);tap(&mut p,Direction(1));tap(&mut p,Pick);
    p.event(Digits,false,now);assert_eq!(p.frame().focus,11);
    p.event(Shift,true,now);tap(&mut p,Pick);p.event(Shift,false,now);tap(&mut p,Pick);
    assert_eq!(String::from_utf16(&p.value).unwrap(),"w@12Ww");
    assert_eq!(&p.frame().preview[..6],b"******");
    tap(&mut p,Reveal);assert_eq!(&p.frame().preview[..6],b"w@12Ww");
    tap(&mut p,Character('🎮'));tap(&mut p,Character('a'));assert_eq!(p.value.len(),8);
    tap(&mut p,Clear);assert!(p.value.is_empty());tap(&mut p,Clear);
    tap(&mut p,Delete);assert_eq!(p.value.len(),6);
    tap(&mut p,Clear);tap(&mut p,Character('2'));tap(&mut p,Clear);tap(&mut p,Clear);
    assert_eq!(p.value,vec![50]);
}
#[test]
fn movement_and_actions(){
    use Key::*;
    let now=Instant::now();
    let mut p=Pad::new(vec![],20,false,false);
    for i in 0..10 {
        for _ in 0..5{tap(&mut p,Direction(2));}
        assert_eq!(p.frame().focus,i);tap(&mut p,Direction(1));
    }
    p.event(Direction(0),true,now);
    assert_eq!(p.tick(now+Duration::from_millis(229)),Effect::Ignore);
    assert_eq!(p.tick(now+Duration::from_millis(230)),Effect::Draw);
    assert_eq!(p.frame().focus,8);p.event(Direction(0),false,now);
    assert_eq!(p.tick(now+Duration::from_secs(1)),Effect::Ignore);
    tap(&mut p,Digits);assert_eq!(p.frame().page,0);
    p.event(Digits,true,now);assert_eq!(p.frame().page,2);
    assert_eq!(&p.frame().cells[..20],b"123!@$%^&+456()[]{}|");
    tap(&mut p,Direction(1));
    for _ in 0..3 {tap(&mut p,Direction(3));tap(&mut p,Pick);}
    assert_eq!(String::from_utf16(&p.value).unwrap(),"580");
    tap(&mut p,Direction(3));tap(&mut p,Direction(0));
    p.event(Pick,true,now);assert_eq!(p.event(Pick,false,now),Effect::Accept);
    p.event(Cancel,true,now);assert_eq!(p.event(Cancel,false,now),Effect::Cancel);
}

#[test]
fn phone_corners_stay_fixed_in_both_cases() {
    use Key::*;
    let mut p = Pad::new(vec![], 10, false, false);
    for case in [0, 1] {
        assert_eq!(p.frame().page, case);
        assert_eq!(p.frame().cells[29], b'-');
        assert_eq!(p.frame().cells[37], b'_');
        tap(&mut p, Symbols);
        assert_eq!(&p.frame().cells[30..33], b"*0#");
        tap(&mut p, Case);
    }
    assert_eq!(p.frame().page, 0);
}

#[test]
fn sticks_repeat_and_triggers_do_not_latch() {
    use Key::*;
    let mut p=Pad::new(vec![],20,false,false);
    let now=Instant::now();
    tap(&mut p,Symbols);
    let focus=p.frame().focus;
    tap(&mut p,Digits);
    tap(&mut p,Shift);
    assert_eq!((p.frame().page,p.frame().focus),(2,focus));
    assert_eq!(p.motion([0.,0.,1.,0.],now),Effect::Draw);
    assert_eq!(p.motion([0.,0.,0.9,0.],now),Effect::Ignore);
    assert_eq!(p.tick(now+Duration::from_millis(164)),Effect::Ignore);
    assert_eq!(p.tick(now+Duration::from_millis(165)),Effect::Draw);
    assert_eq!(p.tick(now+Duration::from_millis(213)),Effect::Draw);
    assert_eq!(p.frame().focus,focus+3);
    p.motion([0.;4],now);
    assert_eq!(p.tick(now+Duration::from_secs(1)),Effect::Ignore);
}
