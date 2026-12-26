fn main() {
    // Listing the commands makes Tauri generate one permission per command, so each window
    // can only call what its file in `capabilities/` allows.
    let commands = tauri_build::AppManifest::new().commands(&[
        "popup_view",
        "popup_resize",
        "popup_close",
        "ask_ai",
        "open_source",
        "open_settings",
        "get_settings",
        "save_api_key",
        "remove_api_key",
        "set_use_ai",
        "set_model",
        "set_shortcut",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("failed to run the Tauri build script");
}
