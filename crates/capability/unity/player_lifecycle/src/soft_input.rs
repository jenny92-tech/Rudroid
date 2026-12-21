//! INPUT:  shared VM player fields, key events and registered Unity keyboard natives
//! OUTPUT:  bounded text entry, key consumption, confirm/cancel and session cleanup
//! POS:    safe Unity Java keyboard bridge; idle frames do no keyboard work
#![forbid(unsafe_code)]
use rudroid_common::{host_api::HostApiV0,jni_abi::declare_field,jni_env::{Arg,JObject,JniEnv,Native}};
use rudroid_unity_common::dispatch_player_input_event;
use std::{ffi::CStr,sync::{OnceLock,atomic::{AtomicBool,AtomicU64,Ordering}}};

const PLAYER:&CStr=c"com/unity3d/player/UnityPlayer";
const MAX_UNITS:usize=32_768;
static FIELDS:OnceLock<[usize;3]>=OnceLock::new();
static HOST:OnceLock<HostApiV0>=OnceLock::new();
// Only an activity hint; text/limits belong to the VM's actual player object.
static ACTIVE:AtomicBool=AtomicBool::new(false);
static GENERATION:AtomicU64=AtomicU64::new(0);

fn optional(env:JniEnv,player:JObject,name:&CStr,sig:&CStr,args:&[Arg])->bool {
    if env.exception_check(){return false;}
    let class=env.get_object_class(player);let method=env.method(class,name,sig);env.delete_local_ref(class);
    let Some(method)=method else {env.exception_clear();return false;};
    env.call_void(player,method,args);!env.exception_check()
}
fn flag(env:JniEnv,player:JObject)->bool {
    FIELDS.get().is_some_and(|f|env.get_boolean_field(player,f[2] as JObject)!=0)
}
fn limit(env:JniEnv,player:JObject)->usize {
    let n=env.get_int_field(player,FIELDS.get().unwrap()[1] as JObject);
    if n>0 {(n as usize).min(MAX_UNITS)}else{MAX_UNITS}
}
#[path="../../../linux/soft_keyboard/model.rs"]
#[allow(dead_code)]
mod keyboard;
use keyboard::bounded;

#[path="../../../linux/soft_keyboard/controller.rs"]
mod controller;
use controller::{Effect,Key,Pad};
use rudroid_common::keyboard_overlay::KeyboardOverlay;
use std::{sync::Mutex,time::Instant};

// The active player owns one Java edit session. Never hold this lock across a
// guest call: nativeSetInputString and nativeSoftInputClosed can reopen it.
struct VisiblePad {
    pad: Pad,
    surface: &'static KeyboardOverlay,
}
static PAD: Mutex<Option<VisiblePad>> = Mutex::new(None);
fn dismiss(){
    if let Some(old)=PAD.lock().unwrap_or_else(|p|p.into_inner()).take(){
        (old.surface.present)(None);
    }
}
fn open_pad(value:Vec<u16>,limit:usize,secure:bool,kind:i32){
    dismiss();
    let Some(host)=HOST.get() else{return;};
    if !host.config_bool(c"soft_input.overlay",true){return;}
    let Some(surface)=host.query_service_typed::<KeyboardOverlay>() else{return;};
    // Unity NumberPad and PhonePad start on digits. DecimalPad needs '.'.
    let pad=Pad::new(value,limit,secure,matches!(kind,4|5));
    let mut slot=PAD.lock().unwrap_or_else(|p|p.into_inner());
    if (surface.present)(Some(&pad.frame())){*slot=Some(VisiblePad{pad,surface});}
}
fn pad_key(code:i32)->Option<Key>{
    use Key::*;
    Some(match code{
        19=>Direction(2),20=>Direction(3),21=>Direction(0),22=>Direction(1),
        23|96=>Pick,99|67=>Delete,100=>Clear,102=>Case,103=>Symbols,104=>Digits,
        105=>Shift,109=>Reveal,66|160|108=>Accept,4|97|111=>Cancel,
        29..=54=>Character((b'a'+(code-29) as u8) as char),
        7..=16=>Character((b'0'+(code-7) as u8) as char),
        62=>Character(' '),55=>Character(','),56=>Character('.'),69=>Character('-'),
        70=>Character('='),76=>Character('/'),77=>Character('@'),
        _ if keys().0.contains(&code)=>Accept,
        _ if keys().1.contains(&code)=>Cancel,
        _=>return None,
    })
}
fn handle_pad(env:JniEnv,player:JObject,event:Option<(i32,i32)>)->bool{
    let mut slot=PAD.lock().unwrap_or_else(|p|p.into_inner());
    let Some(view)=slot.as_mut() else{return false;};
    let now=Instant::now();
    let effect=match event{
        None=>view.pad.tick(now),
        Some((action,code))=>{
            let Some(key)=pad_key(code) else{return true;};
            if action!=0 && action!=1{return true;}
            view.pad.event(key,action==0,now)
        }
    };
    if effect==Effect::Ignore{return true;}
    let value=(effect==Effect::Changed).then(||view.pad.value.clone());
    if matches!(effect,Effect::Changed|Effect::Draw) && !(view.surface.present)(Some(&view.pad.frame())){
        *slot=None;
    }
    drop(slot);
    if let Some(value)=value{
        let text=publish(env,player,&value);apply(env,player,text);env.delete_local_ref(text);
    }else if matches!(effect,Effect::Accept|Effect::Cancel){
        finish(env,player,effect==Effect::Cancel);
    }
    true
}
pub(super) fn tick(env:JniEnv,player:JObject)->Result<(),()>{
    if ACTIVE.load(Ordering::Acquire)&&!env.exception_check()&&flag(env,player){
        handle_pad(env,player,None);
        if env.exception_check(){return Err(());}
    }
    Ok(())
}

fn selected(env:JniEnv,requested:JObject)->Option<Vec<u16>> {
    let host=HOST.get()?;
    let default=std::env::var("BD_SOFT_INPUT_DEFAULT").ok().filter(|s|!s.is_empty())
        .or_else(||host.config_string(c"soft_input.default",MAX_UNITS*4)).unwrap_or_default();
    let force=std::env::var_os("BD_SOFT_INPUT_FORCE_DEFAULT").is_some_and(|s|s!=""&&s!="0")
        ||host.config_bool(c"soft_input.force_default",false);
    let requested=if requested.is_null(){Vec::new()}else{env.with_string_utf16(requested,|s|s.iter().copied().take(MAX_UNITS+1).collect())?};
    Some(if (!force&&!requested.is_empty())||default.is_empty(){requested}else{default.encode_utf16().take(MAX_UNITS+1).collect()})
}
fn publish(env:JniEnv,player:JObject,units:&[u16])->JObject {
    let text=env.new_string(units);env.set_object_field(player,FIELDS.get().unwrap()[0] as JObject,text);text
}
fn apply(env:JniEnv,player:JObject,text:JObject) {
    let length=env.get_string_length(text);
    if optional(env,player,c"nativeSetInputString",c"(Ljava/lang/String;)V",&[Arg::object(text)]) {
        optional(env,player,c"nativeSetInputSelection",c"(II)V",&[Arg::int(length),Arg::int(length)]);
    }
}
pub(super) fn reset(env:JniEnv,player:JObject) {
    dismiss();
    ACTIVE.store(false,Ordering::Release);GENERATION.fetch_add(1,Ordering::Relaxed);
    if let Some(f)=FIELDS.get(){env.set_boolean_field(player,f[2] as JObject,0);env.set_object_field(player,f[0] as JObject,std::ptr::null_mut());}
}
fn finish(env:JniEnv,player:JObject,cancel:bool) {
    let f=FIELDS.get().unwrap();let text=env.get_object_field(player,f[0] as JObject);
    reset(env,player);let generation=GENERATION.load(Ordering::Relaxed);
    if !cancel&&!text.is_null(){apply(env,player,text);}
    if GENERATION.load(Ordering::Relaxed)!=generation{env.delete_local_ref(text);return;}
    optional(env,player,c"nativeSetKeyboardIsVisible",c"(Z)V",&[Arg::bool(false)]);
    if GENERATION.load(Ordering::Relaxed)!=generation{env.delete_local_ref(text);return;}
    if cancel {
        if !optional(env,player,c"nativeSoftInputCanceled",c"()V",&[]){optional(env,player,c"nativeSoftInputClosed",c"()V",&[]);}
    }else{
        optional(env,player,c"nativeSoftInputClosed",c"()V",&[]);
        // Some players clear the edit buffer on close. Preserve the reference's
        // final text publication, unless a callback opened a newer keyboard.
        if GENERATION.load(Ordering::Relaxed)==generation&&!text.is_null(){apply(env,player,text);}
    }
    env.delete_local_ref(text);
}
extern "C" fn show(env:JniEnv,player:JObject,text:JObject,kind:i32,_correct:u8,_multi:u8,secure:u8,_alert:u8,
    _placeholder:JObject,character_limit:i32,_reuse:u8,_hide:u8) {
    let f=FIELDS.get().unwrap();env.set_int_field(player,f[1] as JObject,character_limit);
    let Some(value)=selected(env,text)else{return;};let value=bounded(value,limit(env,player));
    let text=publish(env,player,&value);env.set_boolean_field(player,f[2] as JObject,1);
    open_pad(value,limit(env,player),secure!=0,kind);
    ACTIVE.store(true,Ordering::Release);let generation=GENERATION.fetch_add(1,Ordering::Relaxed).wrapping_add(1);
    apply(env,player,text);env.delete_local_ref(text);
    if GENERATION.load(Ordering::Relaxed)==generation&&flag(env,player){optional(env,player,c"nativeSetKeyboardIsVisible",c"(Z)V",&[Arg::bool(true)]);}
}
extern "C" fn hide(env:JniEnv,player:JObject) {
    reset(env,player);optional(env,player,c"nativeSetKeyboardIsVisible",c"(Z)V",&[Arg::bool(false)]);
}
fn update(env:JniEnv,player:JObject,text:JObject)->Option<u64> {
    let value=bounded(selected(env,text)?,limit(env,player));
    let text=publish(env,player,&value);env.set_boolean_field(player,FIELDS.get().unwrap()[2] as JObject,1);
    ACTIVE.store(true,Ordering::Release);let generation=GENERATION.fetch_add(1,Ordering::Relaxed).wrapping_add(1);
    {
        let mut slot=PAD.lock().unwrap_or_else(|p|p.into_inner());
        if let Some(view)=slot.as_mut(){
            view.pad.replace(value);
            if !(view.surface.present)(Some(&view.pad.frame())){*slot=None;}
        }
    }
    apply(env,player,text);env.delete_local_ref(text);Some(generation)
}
extern "C" fn set_text(env:JniEnv,player:JObject,text:JObject) {update(env,player,text);}
extern "C" fn set_action(env:JniEnv,player:JObject,text:JObject,_action:i32) {
    if update(env,player,text).is_some_and(|g|GENERATION.load(Ordering::Relaxed)==g){finish(env,player,false);}
}
extern "C" fn layout(_env:JniEnv,_player:JObject)->i32{0}

fn key_code(name:&str)->Option<i32> {
    let name=name.trim().to_ascii_uppercase();let name=name.strip_prefix("KEYCODE_").unwrap_or(&name);
    Some(match name {
        "ENTER"=>66,"NUMPAD_ENTER"=>160,"DPAD_CENTER"=>23,"BUTTON_A"|"A"=>96,"BUTTON_B"|"B"=>97,
        "BUTTON_X"|"X"=>99,"BUTTON_Y"|"Y"=>100,"BUTTON_START"|"START"=>108,"BUTTON_SELECT"|"SELECT"=>109,
        "BUTTON_R1"|"R1"|"RB"=>103,"BUTTON_L1"|"L1"|"LB"=>102,"BUTTON_THUMBR"|"THUMBR"|"R3"=>107,
        "BUTTON_THUMBL"|"THUMBL"|"L3"=>106,"BACK"=>4,"ESCAPE"|"ESC"=>111,_=>return None,
    })
}
static KEYS:OnceLock<(Vec<i32>,Vec<i32>)>=OnceLock::new();
fn keys()->&'static (Vec<i32>,Vec<i32>){KEYS.get_or_init(||{
    let parse=|name:&str,key:&CStr,fallback:&str|std::env::var(name).ok().filter(|s|!s.is_empty())
        .or_else(||HOST.get().unwrap().config_string(key,1024)).unwrap_or_else(||fallback.into()).split(',').filter_map(key_code).collect();
    (parse("BD_SOFT_INPUT_CONFIRM_KEYS",c"soft_input.confirm_keys","ENTER,NUMPAD_ENTER,DPAD_CENTER,BUTTON_A,BUTTON_START,BUTTON_R1,BUTTON_THUMBR"),
     parse("BD_SOFT_INPUT_CANCEL_KEYS",c"soft_input.cancel_keys","BACK,ESCAPE,BUTTON_B,BUTTON_SELECT"))
})}
pub(super) fn consume(env:JniEnv,player:JObject,event:JObject)->Result<bool,()> {
    if !ACTIVE.load(Ordering::Acquire)||!flag(env,player){return Ok(false);}
    let class=env.find_class(c"android/view/KeyEvent");let is_key=env.is_instance_of(event,class);
    if !is_key {
        env.delete_local_ref(class);
        if env.exception_check(){return Err(());}
        if PAD.lock().unwrap_or_else(|p|p.into_inner()).is_none(){return Ok(false);}
        // Hat motion accompanies D-pad keys. Read only joystick sticks,
        // never hats or pointer coordinates. No JNI calls under the pad lock.
        let motion=env.find_class(c"android/view/MotionEvent");
        let is_motion=env.is_instance_of(event,motion);
        if !is_motion {
            env.delete_local_ref(motion);
            return if env.exception_check(){Err(())}else{Ok(true)};
        }
        let source=env.method(motion,c"getSource",c"()I");
        let axis=env.method(motion,c"getAxisValue",c"(I)F");
        env.delete_local_ref(motion);
        let (Some(source),Some(axis))=(source,axis) else{return Err(());};
        if env.call_int(event,source,&[]) & 0x01000010 == 0x01000010 {
            let mut axes=[0.;4];
            for (value,id) in axes.iter_mut().zip([0,1,11,14]) {
                *value=env.call_float(event,axis,&[Arg::int(id)]);
                if env.exception_check(){return Err(());}
            }
            let mut slot=PAD.lock().unwrap_or_else(|p|p.into_inner());
            if let Some(view)=slot.as_mut() {
                if view.pad.motion(axes,Instant::now())==Effect::Draw
                    && !(view.surface.present)(Some(&view.pad.frame())) { *slot=None; }
            }
        }
        return if env.exception_check(){Err(())}else{Ok(true)};
    }
    let action=env.method(class,c"getAction",c"()I");let code=env.method(class,c"getKeyCode",c"()I");env.delete_local_ref(class);
    let (Some(action),Some(code))=(action,code)else{return Err(());};
    let action=env.call_int(event,action,&[]);let code=env.call_int(event,code,&[]);
    if env.exception_check(){return Err(());}
    if handle_pad(env,player,Some((action,code))){
        return if env.exception_check(){Err(())}else{Ok(true)};
    }
    if action==1 {
        let keys=keys();
        if keys.0.contains(&code){finish(env,player,false);}
        else if keys.1.contains(&code){finish(env,player,true);}
        else {
            // Keep the legacy X/Y aliases. Text editing is independent of JNI.
            let typed=match code {
                99=>Some('x'),100=>Some('y'),29..=54=>char::from_u32((code-29) as u32+'a' as u32),
                7..=16=>char::from_digit((code-7) as u32,10),62=>Some(' '),
                55=>Some(','),56=>Some('.'),69=>Some('-'),70=>Some('='),76=>Some('/'),77=>Some('@'),
                _=>None,
            };
            if typed.is_none()&&code!=67{return Ok(true);}
            let old=env.get_object_field(player,FIELDS.get().unwrap()[0] as JObject);
            let mut value=if old.is_null(){Vec::new()}else{env.string_utf16(old).unwrap_or_default()};env.delete_local_ref(old);
            keyboard::edit(&mut value,limit(env,player),typed);
            let text=publish(env,player,&value);apply(env,player,text);env.delete_local_ref(text);
        }
    }
    if env.exception_check(){Err(())}else{Ok(true)}
}
extern "C" fn inject(env:JniEnv,player:JObject,event:JObject)->u8 {
    match consume(env,player,event){Ok(true)=>1,Err(())=>0,Ok(false)=>{
        u8::from(dispatch_player_input_event(env,player,event).unwrap_or(false))
    }}
}
pub(super) fn register(env:JniEnv,host:&HostApiV0,legacy:bool)->i32 {
    let owner=if legacy{PLAYER}else{c"com/unity3d/player/UnityPlayerForActivityOrService"};
    let _=HOST.set(*host);
    let mut fields=[0;3];
    let class=env.find_class(owner);
    for (i,(name,sig)) in [(c"_rudroidSoftInputText",c"Ljava/lang/String;"),(c"_rudroidSoftInputLimit",c"I"),(c"_rudroidSoftInputActive",c"Z")].into_iter().enumerate(){
        if declare_field(env,owner,name,sig,false)!=0{env.delete_local_ref(class);return -1;}
        fields[i]=env.get_field_id(class,name,sig) as usize;
    }
    env.delete_local_ref(class);if env.exception_check(){return -1;}let _=FIELDS.set(fields);
    env.register_class(owner,&[
        Native::new10(c"showSoftInput",c"(Ljava/lang/String;IZZZZLjava/lang/String;IZZ)V",show),
        Native::new0(c"hideSoftInput",c"()V",hide),Native::new1(c"setSoftInputStr",c"(Ljava/lang/String;)V",set_text),
        Native::new2(c"setSoftInputStr",c"(Ljava/lang/String;I)V",set_action),Native::new0(c"getKeyboardLayout",c"()I",layout),
        Native::new1(c"injectEvent",c"(Landroid/view/InputEvent;)Z",inject),
    ])
}

#[cfg(test)]
#[path="../tests/unit/keyboard.rs"]
mod pad_tests;
