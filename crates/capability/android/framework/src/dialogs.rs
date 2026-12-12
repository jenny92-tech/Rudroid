//! INPUT: guest dialog construction from il2cpp (AlertDialog.Builder chains)
//! OUTPUT: a headless dialog facade that records what the guest tried to show
//! POS: Android mock behavior; the host has no Android window manager, so a
//! dialog can only be reported, never rendered
#![forbid(unsafe_code)]
use std::ffi::CStr;
use rudroid_common::jni_env::{JObject, JniEnv, Native};

const BUILDER: &CStr = c"android/app/AlertDialog$Builder";
const DIALOG: &CStr = c"android/app/AlertDialog";

fn describe(env: JniEnv, value: JObject) -> String {
    match super::preferences::text(env, value) {
        Some(text) => text.replace('\n', " / "),
        None => "<none>".to_string(),
    }
}

extern "C" fn builder_init(_env: JniEnv, _builder: JObject, _context: JObject) {}
extern "C" fn builder_init_themed(_env: JniEnv, _builder: JObject, _context: JObject, _theme: i32) {}

extern "C" fn set_title(env: JniEnv, builder: JObject, title: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] title: {}", describe(env, title));
    env.new_local_ref(builder)
}
extern "C" fn set_title_resource(env: JniEnv, builder: JObject, resource: i32) -> JObject {
    rudroid_common::diagnostic!("[Dialog] title resource: {resource}");
    env.new_local_ref(builder)
}
extern "C" fn set_message(env: JniEnv, builder: JObject, message: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] message: {}", describe(env, message));
    env.new_local_ref(builder)
}
extern "C" fn set_message_resource(env: JniEnv, builder: JObject, resource: i32) -> JObject {
    rudroid_common::diagnostic!("[Dialog] message resource: {resource}");
    env.new_local_ref(builder)
}
extern "C" fn set_icon(env: JniEnv, builder: JObject, _icon: i32) -> JObject {
    env.new_local_ref(builder)
}
extern "C" fn set_cancelable(env: JniEnv, builder: JObject, _cancelable: u8) -> JObject {
    env.new_local_ref(builder)
}
extern "C" fn set_positive(env: JniEnv, builder: JObject, label: JObject, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] positive button: {}", describe(env, label));
    env.new_local_ref(builder)
}
extern "C" fn set_positive_resource(env: JniEnv, builder: JObject, resource: i32, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] positive button resource: {resource}");
    env.new_local_ref(builder)
}
extern "C" fn set_negative(env: JniEnv, builder: JObject, label: JObject, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] negative button: {}", describe(env, label));
    env.new_local_ref(builder)
}
extern "C" fn set_negative_resource(env: JniEnv, builder: JObject, resource: i32, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] negative button resource: {resource}");
    env.new_local_ref(builder)
}
extern "C" fn set_neutral(env: JniEnv, builder: JObject, label: JObject, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] neutral button: {}", describe(env, label));
    env.new_local_ref(builder)
}
extern "C" fn set_on_cancel_listener(env: JniEnv, builder: JObject, _listener: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] cancel listener registered");
    env.new_local_ref(builder)
}
extern "C" fn set_on_dismiss_listener(env: JniEnv, builder: JObject, _listener: JObject) -> JObject {
    env.new_local_ref(builder)
}
extern "C" fn create(env: JniEnv, _builder: JObject) -> JObject {
    super::java::allocate(env, DIALOG)
}
extern "C" fn show_from_builder(env: JniEnv, builder: JObject) -> JObject {
    rudroid_common::diagnostic!("[Dialog] show requested (headless: nothing rendered)");
    create(env, builder)
}
extern "C" fn show(_env: JniEnv, _dialog: JObject) {
    rudroid_common::diagnostic!("[Dialog] show requested (headless: nothing rendered)");
}
extern "C" fn dismiss(_env: JniEnv, _dialog: JObject) {}
extern "C" fn is_showing(_env: JniEnv, _dialog: JObject) -> u8 { 0 }
extern "C" fn set_dialog_text(env: JniEnv, _dialog: JObject, value: JObject) {
    rudroid_common::diagnostic!("[Dialog] text: {}", describe(env, value));
}
extern "C" fn set_dialog_cancelable(_env: JniEnv, _dialog: JObject, _cancelable: u8) {}

pub(super) fn register(env: JniEnv) -> i32 {
    let builder = [
        Native::new1(c"<init>", c"(Landroid/content/Context;)V", builder_init),
        Native::new2(c"<init>", c"(Landroid/content/Context;I)V", builder_init_themed),
        Native::new1(c"setTitle", c"(Ljava/lang/CharSequence;)Landroid/app/AlertDialog$Builder;", set_title),
        Native::new1(c"setTitle", c"(I)Landroid/app/AlertDialog$Builder;", set_title_resource),
        Native::new1(c"setMessage", c"(Ljava/lang/CharSequence;)Landroid/app/AlertDialog$Builder;", set_message),
        Native::new1(c"setMessage", c"(I)Landroid/app/AlertDialog$Builder;", set_message_resource),
        Native::new1(c"setIcon", c"(I)Landroid/app/AlertDialog$Builder;", set_icon),
        Native::new1(c"setCancelable", c"(Z)Landroid/app/AlertDialog$Builder;", set_cancelable),
        Native::new2(c"setPositiveButton", c"(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;", set_positive),
        Native::new2(c"setPositiveButton", c"(ILandroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;", set_positive_resource),
        Native::new2(c"setNegativeButton", c"(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;", set_negative),
        Native::new2(c"setNegativeButton", c"(ILandroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;", set_negative_resource),
        Native::new2(c"setNeutralButton", c"(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;)Landroid/app/AlertDialog$Builder;", set_neutral),
        Native::new1(c"setOnCancelListener", c"(Landroid/content/DialogInterface$OnCancelListener;)Landroid/app/AlertDialog$Builder;", set_on_cancel_listener),
        Native::new1(c"setOnDismissListener", c"(Landroid/content/DialogInterface$OnDismissListener;)Landroid/app/AlertDialog$Builder;", set_on_dismiss_listener),
        Native::new0(c"create", c"()Landroid/app/AlertDialog;", create),
        Native::new0(c"show", c"()Landroid/app/AlertDialog;", show_from_builder),
    ];
    if env.register_class(BUILDER, &builder) != 0 { return -1; }
    let dialog = [
        Native::new0(c"show", c"()V", show),
        Native::new0(c"dismiss", c"()V", dismiss),
        Native::new0(c"isShowing", c"()Z", is_showing),
        Native::new1(c"setTitle", c"(Ljava/lang/CharSequence;)V", set_dialog_text),
        Native::new1(c"setMessage", c"(Ljava/lang/CharSequence;)V", set_dialog_text),
        Native::new1(c"setCancelable", c"(Z)V", set_dialog_cancelable),
    ];
    if env.register_class(DIALOG, &dialog) != 0 { return -1; }
    if env.exception_check() { -1 } else { 0 }
}