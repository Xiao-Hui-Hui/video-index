//! 抽帧缓存模块（对应需求文档 3.3）。
//!
//! 后台单线程串行抽帧，避免多个 ffmpeg 进程同时抢占磁盘与 CPU。
//! 每帧输出到 `data/previews/<video_id>/<index>.jpg`，前端按需取用。

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::{db, paths, settings};

/// 每个视频抽取的帧数。
pub const FRAME_COUNT: usize = 8;
/// 缩略图宽度（等比缩放，高度自适应）。
const FRAME_WIDTH: u32 = 320;
/// 抽取单帧的时间上限。损坏文件、不可达的网络路径会让 ffmpeg 长时间不返回。
const FRAME_TIMEOUT: Duration = Duration::from_secs(15);
/// 单个视频抽帧任务的总时长上限，避免逐帧超时累积成长时间卡顿。
const TASK_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone)]
pub struct PreviewTask {
    pub video_id: i64,
    pub file_path: String,
    pub duration_sec: Option<i64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewEvent {
    pub video_id: i64,
    pub status: String,
}

pub fn preview_root(video_id: i64) -> PathBuf {
    paths::preview_dir().join(video_id.to_string())
}

/// 启动抽帧工作线程，返回任务投递端。线程独占一个数据库连接。
pub fn spawn_worker(app: AppHandle) -> Sender<PreviewTask> {
    let (tx, rx) = mpsc::channel::<PreviewTask>();
    std::thread::spawn(move || {
        let conn = match db::open_and_init() {
            Ok(conn) => conn,
            Err(e) => {
                eprintln!("抽帧线程无法打开数据库: {e}");
                return;
            }
        };

        for task in rx {
            let status = run_task(&task);
            let dir = preview_root(task.video_id).to_string_lossy().to_string();
            let stored_dir = if status == "ready" { Some(dir) } else { None };
            let _ = conn.execute(
                "UPDATE videos SET preview_status = ?1, preview_dir = ?2 WHERE id = ?3",
                params![status, stored_dir, task.video_id],
            );
            let _ = app.emit(
                "preview-updated",
                PreviewEvent {
                    video_id: task.video_id,
                    status: status.to_string(),
                },
            );

            if status == "ready" {
                enforce_cache_limit(settings::load().cache_limit_mb);
            }
        }
    });
    tx
}

fn run_task(task: &PreviewTask) -> &'static str {
    if !std::path::Path::new(&task.file_path).is_file() {
        return "failed";
    }
    let Some(ffmpeg) = paths::find_tool("ffmpeg") else {
        eprintln!("未找到 ffmpeg，跳过抽帧");
        return "failed";
    };

    let out_dir = preview_root(task.video_id);
    if out_dir.exists() {
        let _ = std::fs::remove_dir_all(&out_dir);
    }
    if std::fs::create_dir_all(&out_dir).is_err() {
        return "failed";
    }

    let task_started = Instant::now();
    let duration = task.duration_sec.unwrap_or(0).max(0) as f64;
    for index in 0..FRAME_COUNT {
        // 整任务兜底：单帧超时 15 秒 × 8 帧会累积到 2 分钟，这里总时长封顶
        if task_started.elapsed() >= TASK_TIMEOUT {
            eprintln!("抽帧任务超时，放弃视频 {}", task.video_id);
            let _ = std::fs::remove_dir_all(&out_dir);
            return "failed";
        }

        // 按 1/(N+1) 间隔均匀取帧；时长未知时退化为固定短间隔
        let offset = if duration > 1.0 {
            duration * (index as f64 + 1.0) / (FRAME_COUNT as f64 + 1.0)
        } else {
            index as f64 * 0.2
        };
        let output = out_dir.join(format!("{index}.jpg"));

        let mut cmd = paths::hidden_command(&ffmpeg);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-ss",
            &format!("{offset:.3}"),
            "-i",
            &task.file_path,
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={FRAME_WIDTH}:-2"),
            "-q:v",
            "4",
        ])
        .arg(&output);

        let ok = paths::status_with_timeout(&mut cmd, FRAME_TIMEOUT)
            .map(|status| status.success())
            .unwrap_or(false);

        if !ok {
            let _ = std::fs::remove_dir_all(&out_dir);
            return "failed";
        }
    }

    "ready"
}

/// 读取某视频的预览帧，返回 data URL 列表。缺失的帧会被跳过。
pub fn load_frames(video_id: i64) -> Vec<String> {
    let dir = preview_root(video_id);
    (0..FRAME_COUNT)
        .filter_map(|index| {
            let bytes = std::fs::read(dir.join(format!("{index}.jpg"))).ok()?;
            Some(format!(
                "data:image/jpeg;base64,{}",
                STANDARD.encode(bytes)
            ))
        })
        .collect()
}

/// 缓存超出上限时，按目录修改时间从旧到新淘汰，直到降到上限以内。
pub fn enforce_cache_limit(limit_mb: u64) {
    let dir = paths::preview_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };

    let mut dirs: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let mut size = 0u64;
        if let Ok(files) = std::fs::read_dir(&path) {
            for file in files.flatten() {
                size += file.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        total += size;
        dirs.push((path, size, mtime));
    }

    let limit = limit_mb.saturating_mul(1024 * 1024);
    if total <= limit {
        return;
    }

    dirs.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, size, _) in dirs {
        if total <= limit {
            break;
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// 清空全部抽帧缓存目录。
pub fn clear_all() -> Result<(), String> {
    let dir = paths::preview_dir();
    let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        result.map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_root_is_under_data_dir() {
        let root = preview_root(42);
        assert!(root.ends_with("42"));
        assert!(root.to_string_lossy().contains("previews"));
    }

    #[test]
    fn load_frames_returns_empty_when_cache_absent() {
        // 不存在的 id 不应报错，只返回空列表
        assert!(load_frames(999_999).is_empty());
    }
}
