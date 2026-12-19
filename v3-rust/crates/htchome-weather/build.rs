//! Windows：把原版 app icon 嵌入 exe 資源（檔案總管/工作列/
//! Alt-Tab 圖示；未嵌入時 Windows 顯示通用圖示）。非 Windows
//! target 直接跳過，macOS build/test 不受影響。

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=app.rc");
        println!("cargo:rerun-if-changed=../../assets/icons/weather_icon.ico");
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("嵌入 Windows app icon 資源失敗");
    }
}
