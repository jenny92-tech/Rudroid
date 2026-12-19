//! INPUT: synthetic package paths
//! OUTPUT: base and split APK resolution
//! POS: framework package path tests
use super::{legacy_base_package_path, split_apk_path};

    #[test]
    fn extracted_only_metadata_keeps_the_legacy_root() {
        let root=std::env::temp_dir().join(format!("rudroid-apk-metadata-extracted-{}",std::process::id()));
        let _=std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dir-assets")).unwrap();
        let extracted=legacy_base_package_path(root.to_str().unwrap());
        assert_eq!(extracted,root.canonicalize().unwrap(),"missing APKs must not poison extracted-only metadata");
        assert!(split_apk_path(root.join("dir-assets").to_str().unwrap()).is_none());
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn real_apk_paths_are_absolute_and_split_directories_are_omitted() {
        let root=std::env::temp_dir().join(format!("rudroid-apk-metadata-real-{}",std::process::id()));
        let _=std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dir-assets")).unwrap();
        std::fs::write(root.join("base.apk"),b"base").unwrap();
        std::fs::write(root.join("config.arm64_v8a.apk"),b"split").unwrap();

        let base=legacy_base_package_path(root.to_str().unwrap());
        assert_eq!(base,root.join("base.apk").canonicalize().unwrap());
        let split=split_apk_path(root.join("config.arm64_v8a.apk").to_str().unwrap()).unwrap();
        assert!(split.is_absolute());
        assert!(split_apk_path(root.join("dir-assets").to_str().unwrap()).is_none());
        assert!(split_apk_path(root.join("missing.apk").to_str().unwrap()).is_none());
        let _=std::fs::remove_dir_all(root);
    }

#[test]
fn extracted_storage_identity_is_openable_and_keeps_package_metadata_consistent() {
    let root = std::env::temp_dir().join(format!("package view {}", std::process::id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let root = root.canonicalize().unwrap();
    std::fs::write(root.join("assets/test"), b"data").unwrap();
    let view = super::PackageView::resolve(root.to_str().unwrap());
    let alias = view.code();
    assert_ne!(alias, root);
    assert_eq!(view.obb(&root), alias);
    assert_eq!(view.obb(&root.join("other")), root.join("other"));
    assert_eq!(std::fs::read(alias.join("assets/test")).unwrap(), b"data");
    assert_eq!(legacy_base_package_path(alias.to_str().unwrap()), alias);
    std::fs::write(root.join("base.apk"), b"base").unwrap();
    assert_eq!(legacy_base_package_path(alias.to_str().unwrap()), root.join("base.apk"));
    assert!(super::PackageView::pin(&root.join("base.apk")).is_none());
    assert!(super::PackageView::pin(&root).is_none());
    drop(view);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn long_symlinked_resource_root_shares_one_identity_with_obb() {
    let temp = std::env::temp_dir().join(format!("obb-alias-{}", std::process::id()));
    let mut root = temp.clone();
    for _ in 0..6 { root.push("游戏 目录 ".repeat(8)); }
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::os::unix::fs::symlink(&root, temp.join("linked")).unwrap();
    let view = super::PackageView::resolve(temp.join("linked").to_str().unwrap());
    let real = super::absolute(&root);
    assert!(real.as_os_str().len() > 512);
    assert_eq!(view.obb(&real), view.code());
    assert!(view.obb(&real).as_os_str().len() < 64);
    assert_eq!(view.obb(&real).canonicalize().unwrap(), real);
    drop(view);
    std::fs::remove_dir_all(temp).unwrap();
}
