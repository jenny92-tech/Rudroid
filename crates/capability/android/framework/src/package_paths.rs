//! INPUT: selected Android package and host paths
//! OUTPUT: package archive identities and split paths
//! POS: Android framework package file resolution
#![forbid(unsafe_code)]
use super::*;

pub(super) fn absolute(path:&std::path::Path)->std::path::PathBuf {
    path.canonicalize().unwrap_or_else(|_|if path.is_absolute(){path.to_owned()}else{std::env::current_dir().unwrap_or_else(|_|"/".into()).join(path)})
}
// Android players may classify code by its mount prefix. Some also consume
// the same directory via getObbDirs with a smaller path buffer. Keep one
// directly openable identity regardless of which JNI accessor runs first.
pub(super) struct PackageView {
    real: std::path::PathBuf,
    pinned: Option<(std::path::PathBuf, std::fs::File)>,
}

impl PackageView {
    fn resolve(configured: &str) -> Self {
        let configured_path = std::path::Path::new(configured);
        let effective = if !configured.is_empty()
            && (configured_path.is_file() || configured_path.is_dir())
        {
            configured_path.to_path_buf()
        } else {
            // Compatibility fallback for placeholder paths (e.g. configs/unity.toml) when
            // running directly inside an extracted Unity root or beside `gamedata/`.
            [".", "gamedata"]
                .into_iter()
                .map(std::path::Path::new)
                .find(|p| p.join("assets/bin/Data").is_dir())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| configured_path.to_path_buf())
        };
        let real = absolute(&effective);
        let pinned = Self::pin(&real);
        Self { real, pinned }
    }

    fn pin(root: &std::path::Path) -> Option<(std::path::PathBuf, std::fs::File)> {
        use std::os::fd::AsRawFd;
        if !root.join("assets").is_dir() || root.join("base.apk").is_file() {
            return None;
        }
        let file = std::fs::File::open(root).ok()?;
        let alias = std::path::PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
        if alias.canonicalize().ok()?.as_path() != root { return None; }
        Some((alias, file))
    }

    pub(super) fn code(&self) -> &std::path::Path {
        self.pinned.as_ref().map_or(&self.real, |(path, _)| path)
    }

    pub(super) fn obb<'a>(&'a self, resolved: &'a std::path::Path) -> &'a std::path::Path {
        if resolved == self.real { self.code() } else { resolved }
    }
}

pub(super) fn package_code_path(host: &rudroid_common::host_api::HostApiV0) -> &'static PackageView {
    static VIEW: OnceLock<PackageView> = OnceLock::new();
    VIEW.get_or_init(|| {
        let configured = configured(host, c"paths.android_package_code", c".");
        let view = PackageView::resolve(&configured);
        rudroid_common::diagnostic!("[PATHS] package {} -> {}", view.real.display(), view.code().display());
        view
    })
}

pub(super) extern "C" fn base_package(env:JniEnv,_context:JObject)->JObject {
    singleton(env,&BASE_PACKAGE,|| {
        let root=code_path(env,std::ptr::null_mut());let text=crate::preferences::text(env,root);env.delete_local_ref(root);
        let Some(text)=text else{return std::ptr::null_mut();};
        let path=legacy_base_package_path(&text);
        crate::preferences::string(env,&path.to_string_lossy())
    })
}

pub(super) fn split_packages(env:JniEnv)->*mut c_void {
    let Some(host)=crate::HOST.get() else{return std::ptr::null_mut();};
    let count=host.config_len(c"paths.android_source_dirs").min(rudroid_common::android_assets::MAX_PACKS as u32);
    let mut paths=Vec::new();
    for index in 0..count {
        let key=format!("paths.android_source_dirs.{index}");
        let Ok(key)=CString::new(key) else{return std::ptr::null_mut();};
        let Some(value)=host.config_path(&key) else{continue;};
        if let Some(path)=split_apk_path(&value){paths.push(path);}
    }
    // Legacy extracted installs may list only "./". No directory is an APK,
    // but Unity needs the installed PAD identities before the first scene.
    // Explicit real splits win. The shared resolver already filters empty packs.
    if paths.is_empty() {
        use rudroid_common::android_assets::{MAX_PACKS, SPLIT};
        for index in 0..MAX_PACKS {
            match host.asset_path(SPLIT, c"", None, index as u32) {
                Ok(Some(path)) => paths.push(std::path::PathBuf::from(path.to_string_lossy().as_ref())),
                Ok(None) => break,
                Err(_) => return std::ptr::null_mut(),
            }
        }
    }
    if paths.is_empty(){return std::ptr::null_mut();}
    let class=env.find_class(c"java/lang/String");let array=env.new_object_array(paths.len() as i32,class,std::ptr::null_mut());
    for (index,path) in paths.iter().enumerate(){
        let value=crate::preferences::string(env,&path.to_string_lossy());env.set_object_array_element(array,index as i32,value);crate::preferences::delete(env,value);
    }
    crate::preferences::delete(env,class);array
}

/// Generic sourceDir compatibility: prefer a real APK beside the configured
/// tree, but retain the extracted root when an existing title has no APK.
/// Soul Knight's exact three-container requirement is enforced in its own
/// gamepatch before any SDK call.
fn legacy_base_package_path(configured:&str)->std::path::PathBuf {
    // code_path already resolved the package. Do not turn its live
    // directory descriptor back into the host mount path.
    let input = std::path::Path::new(configured);
    let path = if input.is_absolute() { input.to_owned() } else { absolute(input) };
    let candidate=if path.is_dir(){path.join("base.apk")}else{path.clone()};
    candidate.is_file().then(|| absolute(&candidate))
        .or_else(||path.is_file().then_some(path.clone()))
        .unwrap_or(path)
}

/// Only real APK files count as explicit splits. Virtual identities come
/// exclusively from the shared asset resolver, never from a configured path.
fn split_apk_path(configured:&str)->Option<std::path::PathBuf> {
    if configured.is_empty(){return None;}
    let path=absolute(std::path::Path::new(configured));
    (path.is_file() && path.extension().and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("apk")))
        .then_some(path)
}


#[cfg(test)]
#[path="../tests/unit/package_paths.rs"]
mod tests;
