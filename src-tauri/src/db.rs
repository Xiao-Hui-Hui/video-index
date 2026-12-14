use std::sync::mpsc::Sender;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::paths;
use crate::preview::PreviewTask;
use crate::settings::Settings;

pub struct AppState {
    pub conn: Mutex<Connection>,
    pub preview_tx: Sender<PreviewTask>,
    pub settings: Mutex<Settings>,
}

/// 打开数据库并建表。数据库随程序目录存放，便于整体迁移。
pub fn open_and_init() -> rusqlite::Result<Connection> {
    let conn = Connection::open(paths::db_path())?;
    // 抽帧线程持有独立连接，设置忙等待避免写锁冲突直接报错
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    init_schema(&conn)?;
    Ok(conn)
}

pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS videos (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    file_path       TEXT    NOT NULL UNIQUE,
    norm_key        TEXT    NOT NULL UNIQUE,   -- 规范化路径键（小写/统一分隔符），跨大小写去重
    file_name       TEXT    NOT NULL,
    display_name    TEXT,                     -- 用户自定义显示名，为空时回落到 file_name
    file_size       INTEGER NOT NULL DEFAULT 0,
    duration_sec    INTEGER,
    is_missing      INTEGER NOT NULL DEFAULT 0,

    feedback_score  INTEGER NOT NULL DEFAULT 0,
    click_count     INTEGER NOT NULL DEFAULT 0,

    preview_dir     TEXT,
    preview_status  TEXT    NOT NULL DEFAULT 'none',

    created_at      INTEGER NOT NULL,
    last_played_at  INTEGER
);

CREATE TABLE IF NOT EXISTS tags (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS video_tags (
    video_id INTEGER NOT NULL,
    tag_id   INTEGER NOT NULL,
    PRIMARY KEY (video_id, tag_id),
    FOREIGN KEY (video_id) REFERENCES videos(id) ON DELETE CASCADE,
    FOREIGN KEY (tag_id)   REFERENCES tags(id)   ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_videos_feedback_score ON videos(feedback_score);
CREATE INDEX IF NOT EXISTS idx_videos_click_count    ON videos(click_count);
CREATE INDEX IF NOT EXISTS idx_videos_last_played    ON videos(last_played_at);
CREATE INDEX IF NOT EXISTS idx_video_tags_tag_id     ON video_tags(tag_id);
"#;

fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    migrate(conn)?;
    Ok(())
}

/// 老库补列。用 PRAGMA 判断而不是靠捕获建列错误，避免掩盖真正的问题。
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let exists = {
        let mut stmt = conn.prepare("PRAGMA table_info(videos)")?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        names.iter().any(|name| name == "display_name")
    };
    if !exists {
        conn.execute("ALTER TABLE videos ADD COLUMN display_name TEXT", [])?;
    }
    Ok(())
}

pub fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
