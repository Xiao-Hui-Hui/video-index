use std::path::{Path, PathBuf};

use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection, OptionalExtension};
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::db::{now_ts, AppState};
use crate::models::{ImportResult, PlayResult, TagDto, VideoDto, VideoQuery};
use crate::paths;
use crate::preview::{self, PreviewTask};
use crate::recommend::{self, VideoFeature, Weights};
use crate::settings::{self, Settings};

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/* ---------------------------------------------------------------- 导入 */

/// 导入视频文件。按规范化路径去重，自动跳过不存在的文件与非视频扩展名。
#[tauri::command]
pub fn import_videos(state: State<AppState>, paths: Vec<String>) -> Result<ImportResult, String> {
    let mut result = ImportResult {
        imported: 0,
        skipped_duplicate: 0,
        skipped_invalid: 0,
        errors: Vec::new(),
        imported_ids: Vec::new(),
    };

    let mut files: Vec<PathBuf> = Vec::new();
    for raw in paths {
        let path = PathBuf::from(&raw);
        if path.is_dir() {
            collect_videos(&path, &mut files);
        } else if path.is_file() {
            if paths::is_video(&path) {
                files.push(path);
            } else {
                result.skipped_invalid += 1;
            }
        } else {
            result.skipped_invalid += 1;
        }
    }

    let ffprobe = paths::find_tool("ffprobe");
    let conn = state.conn.lock().map_err(err)?;
    let now = now_ts();

    for path in files {
        let display_path = path.to_string_lossy().to_string();
        let key = paths::norm_key(&display_path);
        let file_name = paths::file_name_of(&path);
        let size = std::fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0);
        let duration = ffprobe
            .as_deref()
            .and_then(|p| probe_duration(p, &path));

        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO videos
                   (file_path, norm_key, file_name, file_size, duration_sec, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![&display_path, &key, &file_name, size, duration, now],
            )
            .map_err(err)?;

        if inserted == 1 {
            result.imported += 1;
            result.imported_ids.push(conn.last_insert_rowid());
        } else {
            result.skipped_duplicate += 1;
        }
    }

    Ok(result)
}

fn collect_videos(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_videos(&path, out);
        } else if paths::is_video(&path) {
            out.push(path);
        }
    }
}

/// 单个文件的时长探测上限。正常文件是毫秒级，损坏文件或不可达路径不能无限等。
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

fn probe_duration(ffprobe: &Path, media: &Path) -> Option<i64> {
    let mut cmd = paths::hidden_command(ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(media);

    let output = paths::output_with_timeout(&mut cmd, PROBE_TIMEOUT)?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse::<f64>()
        .ok()
        .map(|v| v.round() as i64)
}

/* ---------------------------------------------------------------- 查询 */

/// 列表查询：关键词、标签（AND/OR）、状态过滤、排序。
#[tauri::command]
pub fn list_videos(state: State<AppState>, query: VideoQuery) -> Result<Vec<VideoDto>, String> {
    let weights = state.settings.lock().map_err(err)?.weights;
    let conn = state.conn.lock().map_err(err)?;
    query_videos(&conn, &query, &weights)
}

/// 列表查询主体，与 Tauri 状态解耦以便单元测试。
fn query_videos(
    conn: &Connection,
    query: &VideoQuery,
    weights: &Weights,
) -> Result<Vec<VideoDto>, String> {
    let mut sql = String::from(
        "SELECT v.id, v.file_path, v.file_name, v.display_name, v.file_size, v.duration_sec, \
         v.is_missing, v.feedback_score, v.click_count, v.preview_dir, v.preview_status, \
         v.created_at, v.last_played_at FROM videos v WHERE 1=1",
    );
    let mut args: Vec<SqlValue> = Vec::new();

    if !query.keyword.trim().is_empty() {
        let like = format!("%{}%", query.keyword.trim());
        sql.push_str(
            " AND (v.file_name LIKE ? OR v.display_name LIKE ? OR EXISTS (
                 SELECT 1 FROM video_tags vt JOIN tags t ON t.id = vt.tag_id
                 WHERE vt.video_id = v.id AND t.name LIKE ?))",
        );
        args.push(SqlValue::Text(like.clone()));
        args.push(SqlValue::Text(like.clone()));
        args.push(SqlValue::Text(like));
    }

    match query.status.as_str() {
        "positive" => sql.push_str(" AND v.feedback_score > 0"),
        "negative" => sql.push_str(" AND v.feedback_score < 0"),
        "zero" => sql.push_str(" AND v.feedback_score = 0"),
        "untagged" => sql.push_str(
            " AND NOT EXISTS (SELECT 1 FROM video_tags vt WHERE vt.video_id = v.id)",
        ),
        "missing" => sql.push_str(" AND v.is_missing = 1"),
        _ => {}
    }

    if !query.tag_ids.is_empty() {
        let placeholders = vec!["?"; query.tag_ids.len()].join(",");
        if query.tag_match_all {
            sql.push_str(&format!(
                " AND (SELECT COUNT(DISTINCT vt.tag_id) FROM video_tags vt
                       WHERE vt.video_id = v.id AND vt.tag_id IN ({placeholders})) = {}",
                query.tag_ids.len()
            ));
        } else {
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM video_tags vt
                       WHERE vt.video_id = v.id AND vt.tag_id IN ({placeholders}))"
            ));
        }
        for id in &query.tag_ids {
            args.push(SqlValue::Integer(*id));
        }
    }

    // 推荐度排序需要 ln 计算，SQL 侧无法完成，改在 Rust 侧对全库打分后排序
    let by_recommend = query.sort == "recommend";
    if !by_recommend {
        let order = match query.sort.as_str() {
            "score" => "v.feedback_score DESC, v.click_count DESC",
            "clicks" => "v.click_count DESC, v.feedback_score DESC",
            "created" => "v.created_at DESC",
            "lastPlayed" => "v.last_played_at IS NULL, v.last_played_at DESC",
            _ => "v.created_at DESC",
        };
        sql.push_str(&format!(" ORDER BY {order}"));
    }

    let mut stmt = conn.prepare(&sql).map_err(err)?;
    let mut videos: Vec<VideoDto> = stmt
        .query_map(params_from_iter(args), |row| {
            Ok(VideoDto {
                id: row.get(0)?,
                file_path: row.get(1)?,
                file_name: row.get(2)?,
                display_name: row.get(3)?,
                file_size: row.get(4)?,
                duration_sec: row.get(5)?,
                is_missing: row.get::<_, i64>(6)? != 0,
                feedback_score: row.get(7)?,
                click_count: row.get(8)?,
                preview_dir: row.get(9)?,
                preview_status: row.get(10)?,
                created_at: row.get(11)?,
                last_played_at: row.get(12)?,
                tags: Vec::new(),
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;

    if by_recommend {
        let features = load_features(conn)?;
        let ranked = recommend::rank(&features, weights);
        let rank_of: std::collections::HashMap<i64, usize> = ranked
            .iter()
            .enumerate()
            .map(|(index, (id, _))| (*id, index))
            .collect();
        videos.sort_by_key(|v| rank_of.get(&v.id).copied().unwrap_or(usize::MAX));
    }

    // 一次性补齐标签，避免 N+1 查询
    if !videos.is_empty() {
        let tag_rows = tags_for_videos(conn)?;
        for video in &mut videos {
            video.tags = tag_rows
                .iter()
                .filter(|(vid, _)| *vid == video.id)
                .map(|(_, tag)| tag.clone())
                .collect();
        }
    }

    Ok(videos)
}

fn tags_for_videos(conn: &Connection) -> Result<Vec<(i64, TagDto)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT vt.video_id, t.id, t.name, 0
             FROM video_tags vt JOIN tags t ON t.id = vt.tag_id
             ORDER BY t.name",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                TagDto {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    video_count: 0,
                },
            ))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

/// 加载全库推荐特征。标签偏好分需要基于全部视频计算，不受当前筛选条件影响。
fn load_features(conn: &Connection) -> Result<Vec<VideoFeature>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT v.id, v.feedback_score, v.click_count, vt.tag_id
             FROM videos v LEFT JOIN video_tags vt ON vt.video_id = v.id
             ORDER BY v.id, vt.tag_id",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;

    let mut features: Vec<VideoFeature> = Vec::new();
    for (id, feedback_score, click_count, tag_id) in rows {
        match features.last_mut() {
            Some(last) if last.id == id => {
                if let Some(tag_id) = tag_id {
                    last.tag_ids.push(tag_id);
                }
            }
            _ => features.push(VideoFeature {
                id,
                feedback_score,
                click_count,
                tag_ids: tag_id.into_iter().collect(),
            }),
        }
    }
    Ok(features)
}

/// 全库视频总数，与筛选条件无关，用于左侧「全部」计数。
#[tauri::command]
pub fn count_videos(state: State<AppState>) -> Result<i64, String> {
    let conn = state.conn.lock().map_err(err)?;
    conn.query_row("SELECT COUNT(*) FROM videos", [], |row| row.get(0))
        .map_err(err)
}

/* ---------------------------------------------------------------- 标签 */

#[tauri::command]
pub fn list_tags(state: State<AppState>) -> Result<Vec<TagDto>, String> {
    let conn = state.conn.lock().map_err(err)?;
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.name, (SELECT COUNT(*) FROM video_tags vt WHERE vt.tag_id = t.id)
             FROM tags t ORDER BY t.name",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(TagDto {
                id: row.get(0)?,
                name: row.get(1)?,
                video_count: row.get(2)?,
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

#[tauri::command]
pub fn create_tag(state: State<AppState>, name: String) -> Result<TagDto, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("标签名不能为空".into());
    }
    let conn = state.conn.lock().map_err(err)?;
    conn.execute(
        "INSERT OR IGNORE INTO tags (name, created_at) VALUES (?1, ?2)",
        params![trimmed, now_ts()],
    )
    .map_err(err)?;
    let (id, video_count) = conn
        .query_row(
            "SELECT id, (SELECT COUNT(*) FROM video_tags vt WHERE vt.tag_id = tags.id)
             FROM tags WHERE name = ?1",
            params![trimmed],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .map_err(err)?;
    Ok(TagDto {
        id,
        name: trimmed,
        video_count,
    })
}

#[tauri::command]
pub fn rename_tag(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("标签名不能为空".into());
    }
    let conn = state.conn.lock().map_err(err)?;
    conn.execute("UPDATE tags SET name = ?1 WHERE id = ?2", params![trimmed, id])
        .map_err(err)?;
    Ok(())
}

/// 合并标签：把源标签的关联迁移到目标标签后删除源标签。
#[tauri::command]
pub fn merge_tags(state: State<AppState>, source_id: i64, target_id: i64) -> Result<(), String> {
    if source_id == target_id {
        return Err("源标签与目标标签不能相同".into());
    }
    let mut conn = state.conn.lock().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    tx.execute(
        "INSERT OR IGNORE INTO video_tags (video_id, tag_id)
         SELECT video_id, ?2 FROM video_tags WHERE tag_id = ?1",
        params![source_id, target_id],
    )
    .map_err(err)?;
    tx.execute("DELETE FROM tags WHERE id = ?1", params![source_id])
        .map_err(err)?;
    tx.commit().map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn delete_tag(state: State<AppState>, id: i64) -> Result<(), String> {
    let conn = state.conn.lock().map_err(err)?;
    conn.execute("DELETE FROM tags WHERE id = ?1", params![id])
        .map_err(err)?;
    Ok(())
}

/* ---------------------------------------------------------------- 绑定 */

/// 批量打标：标签不存在时自动创建。
#[tauri::command]
pub fn add_tags(
    state: State<AppState>,
    video_ids: Vec<i64>,
    tag_names: Vec<String>,
) -> Result<(), String> {
    let mut conn = state.conn.lock().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    let now = now_ts();
    for raw in tag_names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO tags (name, created_at) VALUES (?1, ?2)",
            params![name, now],
        )
        .map_err(err)?;
        let tag_id: i64 = tx
            .query_row("SELECT id FROM tags WHERE name = ?1", params![name], |r| r.get(0))
            .map_err(err)?;
        for video_id in &video_ids {
            tx.execute(
                "INSERT OR IGNORE INTO video_tags (video_id, tag_id) VALUES (?1, ?2)",
                params![video_id, tag_id],
            )
            .map_err(err)?;
        }
    }
    tx.commit().map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn remove_tag(state: State<AppState>, video_ids: Vec<i64>, tag_id: i64) -> Result<(), String> {
    let mut conn = state.conn.lock().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    for video_id in &video_ids {
        tx.execute(
            "DELETE FROM video_tags WHERE video_id = ?1 AND tag_id = ?2",
            params![video_id, tag_id],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(())
}

/* ---------------------------------------------------------------- 打分 */

/// 点赞/点踩累计分：delta 为 +1 / -1，可连续点击。
#[tauri::command]
pub fn adjust_score(state: State<AppState>, video_id: i64, delta: i64) -> Result<i64, String> {
    let conn = state.conn.lock().map_err(err)?;
    conn.execute(
        "UPDATE videos SET feedback_score = feedback_score + ?1 WHERE id = ?2",
        params![delta, video_id],
    )
    .map_err(err)?;
    conn.query_row(
        "SELECT feedback_score FROM videos WHERE id = ?1",
        params![video_id],
        |r| r.get(0),
    )
    .map_err(err)
}

/* ---------------------------------------------------------------- 播放 */

/// 调用系统默认播放器打开视频，同时累加点击次数并更新最近播放时间。
#[tauri::command]
pub fn play_video(
    app: tauri::AppHandle,
    state: State<AppState>,
    video_id: i64,
) -> Result<PlayResult, String> {
    let (path, is_missing): (String, i64) = {
        let conn = state.conn.lock().map_err(err)?;
        conn.query_row(
            "SELECT file_path, is_missing FROM videos WHERE id = ?1",
            params![video_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?
    };

    if is_missing != 0 || !Path::new(&path).exists() {
        let conn = state.conn.lock().map_err(err)?;
        conn.execute("UPDATE videos SET is_missing = 1 WHERE id = ?1", params![video_id])
            .map_err(err)?;
        return Err("文件已失效，请重新定位或移除记录".into());
    }

    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| format!("调用系统播放器失败: {e}"))?;

    let now = now_ts();
    let conn = state.conn.lock().map_err(err)?;
    conn.execute(
        "UPDATE videos SET click_count = click_count + 1, last_played_at = ?1 WHERE id = ?2",
        params![now, video_id],
    )
    .map_err(err)?;
    let click_count: i64 = conn
        .query_row(
            "SELECT click_count FROM videos WHERE id = ?1",
            params![video_id],
            |r| r.get(0),
        )
        .map_err(err)?;
    Ok(PlayResult {
        click_count,
        last_played_at: now,
    })
}

/// 设置自定义显示名。传空字符串或 null 表示清除，前端回落到文件名。
#[tauri::command]
pub fn rename_display_name(
    state: State<AppState>,
    video_id: i64,
    name: Option<String>,
) -> Result<(), String> {
    let conn = state.conn.lock().map_err(err)?;
    let value = name
        .map(|raw| raw.trim().to_string())
        .filter(|trimmed| !trimmed.is_empty());
    conn.execute(
        "UPDATE videos SET display_name = ?1 WHERE id = ?2",
        params![value, video_id],
    )
    .map_err(err)?;
    Ok(())
}

/* ---------------------------------------------------------------- 失效 */

/// 扫描全部记录，标记文件已不存在的行为 is_missing = 1。返回新标记数量。
#[tauri::command]
pub fn rescan_missing(state: State<AppState>) -> Result<i64, String> {
    let conn = state.conn.lock().map_err(err)?;
    let mut stmt = conn
        .prepare("SELECT id, file_path FROM videos")
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    drop(stmt);

    let mut changed = 0i64;
    for (id, path) in rows {
        let missing = if Path::new(&path).exists() { 0 } else { 1 };
        let n = conn
            .execute("UPDATE videos SET is_missing = ?1 WHERE id = ?2", params![missing, id])
            .map_err(err)?;
        if n == 1 && missing == 1 {
            changed += 1;
        }
    }
    Ok(changed)
}

/// 重新绑定/定位：把记录指向新的文件路径。
///
/// 目标可能完全是另一个视频，所以旧预览帧必须作废，并自动重新排队抽帧，
/// 否则界面上会继续显示上一个文件的画面。
#[tauri::command]
pub fn relocate_video(state: State<AppState>, video_id: i64, new_path: String) -> Result<(), String> {
    let path = PathBuf::from(&new_path);
    if !path.is_file() {
        return Err("目标文件不存在".into());
    }

    // 换了文件，时长要重新探测
    let duration = paths::find_tool("ffprobe").and_then(|probe| probe_duration(&probe, &path));

    // 旧缓存目录直接删掉
    let _ = std::fs::remove_dir_all(preview::preview_root(video_id));

    let conn = state.conn.lock().map_err(err)?;
    conn.execute(
        "UPDATE videos SET file_path = ?1, norm_key = ?2, file_name = ?3, file_size = ?4,
                duration_sec = ?5, is_missing = 0, preview_status = 'pending', preview_dir = NULL
         WHERE id = ?6",
        params![
            path.to_string_lossy().to_string(),
            paths::norm_key(&new_path),
            paths::file_name_of(&path),
            std::fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0),
            duration,
            video_id
        ],
    )
    .map_err(err)?;

    // 自动排队重新抽帧，用户不需要再手动点重建
    let _ = state.preview_tx.send(PreviewTask {
        video_id,
        file_path: new_path,
        duration_sec: duration,
    });

    Ok(())
}

/// 移除记录（连带标签关联，外键级联删除）。
#[tauri::command]
pub fn remove_videos(state: State<AppState>, video_ids: Vec<i64>) -> Result<(), String> {
    let mut conn = state.conn.lock().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    for id in &video_ids {
        tx.execute("DELETE FROM videos WHERE id = ?1", params![id])
            .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(())
}

/// 在资源管理器中定位文件（辅助排查失效记录）。
#[tauri::command]
pub fn reveal_in_explorer(app: tauri::AppHandle, state: State<AppState>, video_id: i64) -> Result<(), String> {
    let path: String = {
        let conn = state.conn.lock().map_err(err)?;
        conn.query_row(
            "SELECT file_path FROM videos WHERE id = ?1",
            params![video_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?
        .ok_or("记录不存在")?
    };
    let dir = Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .ok_or("无法定位父目录")?;
    app.opener()
        .open_path(dir, None::<&str>)
        .map_err(|e| e.to_string())
}

/* ---------------------------------------------------------------- 抽帧 */

/// 投递抽帧任务（后台串行执行），立即返回入队数量。
#[tauri::command]
pub fn start_previews(state: State<AppState>, video_ids: Vec<i64>) -> Result<usize, String> {
    if !state.settings.lock().map_err(err)?.preview_enabled {
        return Ok(0);
    }
    let conn = state.conn.lock().map_err(err)?;
    let mut queued = 0usize;
    for video_id in &video_ids {
        let row = conn
            .query_row(
                "SELECT file_path, duration_sec FROM videos WHERE id = ?1",
                params![video_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .optional()
            .map_err(err)?;
        let Some((file_path, duration_sec)) = row else {
            continue;
        };
        conn.execute(
            "UPDATE videos SET preview_status = 'pending' WHERE id = ?1",
            params![video_id],
        )
        .map_err(err)?;
        let task = PreviewTask {
            video_id: *video_id,
            file_path,
            duration_sec,
        };
        if state.preview_tx.send(task).is_ok() {
            queued += 1;
        }
    }
    Ok(queued)
}

/// 读取已缓存的预览帧，返回 data URL 列表。
#[tauri::command]
pub fn get_preview_frames(video_id: i64) -> Vec<String> {
    preview::load_frames(video_id)
}

/// 清空抽帧缓存并重置全部记录的状态。
#[tauri::command]
pub fn clear_previews(state: State<AppState>) -> Result<(), String> {
    let conn = state.conn.lock().map_err(err)?;
    preview::clear_all()?;
    conn.execute(
        "UPDATE videos SET preview_status = 'none', preview_dir = NULL",
        [],
    )
    .map_err(err)?;
    Ok(())
}

/* ---------------------------------------------------------------- 设置 */

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Result<Settings, String> {
    Ok(state.settings.lock().map_err(err)?.clone())
}

#[tauri::command]
pub fn save_settings(state: State<AppState>, settings: Settings) -> Result<(), String> {
    settings::save(&settings)?;
    *state.settings.lock().map_err(err)? = settings;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::SCHEMA;

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().expect("打开内存库");
        conn.execute_batch(SCHEMA).expect("建表");
        conn
    }

    fn insert_video(conn: &Connection, id: i64, name: &str) {
        conn.execute(
            "INSERT INTO videos (id, file_path, norm_key, file_name, created_at)
             VALUES (?1, ?2, ?2, ?3, 0)",
            params![id, name, name],
        )
        .expect("插入视频");
    }

    fn insert_tag(conn: &Connection, id: i64, name: &str) {
        conn.execute(
            "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, 0)",
            params![id, name],
        )
        .expect("插入标签");
    }

    fn bind(conn: &Connection, video_id: i64, tag_id: i64) {
        conn.execute(
            "INSERT INTO video_tags (video_id, tag_id) VALUES (?1, ?2)",
            params![video_id, tag_id],
        )
        .expect("绑定标签");
    }

    /// 一个视频挂多个标签时，LEFT JOIN 会产生多行，必须按视频聚合成一条特征。
    #[test]
    fn load_features_groups_multiple_tags_per_video() {
        let conn = mem_db();
        insert_video(&conn, 1, "a.mp4");
        insert_video(&conn, 2, "b.mp4");
        insert_tag(&conn, 10, "动作");
        insert_tag(&conn, 20, "科幻");
        bind(&conn, 1, 10);
        bind(&conn, 1, 20);
        bind(&conn, 2, 10);

        let features = load_features(&conn).expect("加载特征");

        assert_eq!(features.len(), 2, "两个视频只应产生两条特征");
        assert_eq!(features[0].id, 1);
        assert_eq!(features[0].tag_ids, vec![10, 20]);
        assert_eq!(features[1].id, 2);
        assert_eq!(features[1].tag_ids, vec![10]);
    }

    /// 没有标签的视频也必须保留在特征列表中，否则自身交互分不会参与排序。
    #[test]
    fn load_features_keeps_untagged_video() {
        let conn = mem_db();
        insert_video(&conn, 1, "a.mp4");
        conn.execute("UPDATE videos SET feedback_score = 7 WHERE id = 1", [])
            .expect("设置分数");

        let features = load_features(&conn).expect("加载特征");

        assert_eq!(features.len(), 1);
        assert!(features[0].tag_ids.is_empty());
        assert_eq!(features[0].feedback_score, 7);
    }

    fn query_with(sort: &str) -> VideoQuery {
        VideoQuery {
            keyword: String::new(),
            tag_ids: Vec::new(),
            tag_match_all: false,
            status: "all".to_string(),
            sort: sort.to_string(),
        }
    }

    /// 推荐度排序必须按算出的分数降序，而不是按 id 或导入顺序。
    #[test]
    fn recommend_sort_orders_by_score_desc() {
        let conn = mem_db();
        insert_video(&conn, 1, "a.mp4");
        insert_video(&conn, 2, "b.mp4");
        insert_video(&conn, 3, "c.mp4");
        conn.execute("UPDATE videos SET feedback_score = 5 WHERE id = 1", [])
            .expect("设置正分");
        conn.execute("UPDATE videos SET feedback_score = -3 WHERE id = 3", [])
            .expect("设置负分");

        let list = query_videos(&conn, &query_with("recommend"), &Weights::default())
            .expect("查询");
        let ids: Vec<i64> = list.iter().map(|v| v.id).collect();

        assert_eq!(ids, vec![1, 2, 3]);
    }

    /// 标签筛选的 OR 与 AND 语义必须不同。
    #[test]
    fn tag_filter_switches_between_any_and_all() {
        let conn = mem_db();
        insert_video(&conn, 1, "a.mp4");
        insert_video(&conn, 2, "b.mp4");
        insert_tag(&conn, 10, "动作");
        insert_tag(&conn, 20, "科幻");
        bind(&conn, 1, 10);
        bind(&conn, 1, 20);
        bind(&conn, 2, 10);

        let mut q = query_with("created");
        q.tag_ids = vec![10, 20];

        q.tag_match_all = false;
        assert_eq!(query_videos(&conn, &q, &Weights::default()).expect("OR 查询").len(), 2);

        q.tag_match_all = true;
        let all = query_videos(&conn, &q, &Weights::default()).expect("AND 查询");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, 1);
    }

    /// 「未打标」状态只返回没有任何标签的视频。
    #[test]
    fn untagged_status_excludes_labeled_videos() {
        let conn = mem_db();
        insert_video(&conn, 1, "a.mp4");
        insert_video(&conn, 2, "b.mp4");
        insert_tag(&conn, 10, "动作");
        bind(&conn, 1, 10);

        let mut q = query_with("created");
        q.status = "untagged".to_string();
        let list = query_videos(&conn, &q, &Weights::default()).expect("查询");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 2);
    }

    /// 「文件失效」筛选只返回 is_missing = 1 的记录。
    #[test]
    fn missing_status_returns_only_broken_paths() {
        let conn = mem_db();
        insert_video(&conn, 1, "ok.mp4");
        insert_video(&conn, 2, "gone.mp4");
        conn.execute("UPDATE videos SET is_missing = 1 WHERE id = 2", [])
            .expect("标记失效");

        let mut q = query_with("created");
        q.status = "missing".to_string();
        let list = query_videos(&conn, &q, &Weights::default()).expect("查询");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 2);
        assert!(list[0].is_missing);
    }
}
