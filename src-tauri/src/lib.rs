mod commands;
mod db;
mod models;
mod paths;
mod preview;
mod recommend;
mod settings;

use std::sync::Mutex;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let conn = db::open_and_init()?;
            // 抽帧队列在内存中，进程退出后 pending 任务会丢失，启动时重置以便重新排队
            conn.execute_batch(
                "UPDATE videos SET preview_status = 'none' WHERE preview_status = 'pending'",
            )?;
            let preview_tx = preview::spawn_worker(app.handle().clone());
            app.manage(db::AppState {
                conn: Mutex::new(conn),
                preview_tx,
                settings: Mutex::new(settings::load()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::import_videos,
            commands::list_videos,
            commands::count_videos,
            commands::list_tags,
            commands::create_tag,
            commands::rename_tag,
            commands::merge_tags,
            commands::delete_tag,
            commands::add_tags,
            commands::remove_tag,
            commands::adjust_score,
            commands::play_video,
            commands::rename_display_name,
            commands::rescan_missing,
            commands::relocate_video,
            commands::remove_videos,
            commands::reveal_in_explorer,
            commands::start_previews,
            commands::get_preview_frames,
            commands::clear_previews,
            commands::get_settings,
            commands::save_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
