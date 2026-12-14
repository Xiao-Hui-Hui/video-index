use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoDto {
    pub id: i64,
    pub file_path: String,
    pub file_name: String,
    /// 用户自定义显示名，为空时前端回落到 file_name
    pub display_name: Option<String>,
    pub file_size: i64,
    pub duration_sec: Option<i64>,
    pub is_missing: bool,
    pub feedback_score: i64,
    pub click_count: i64,
    pub preview_dir: Option<String>,
    pub preview_status: String,
    pub created_at: i64,
    pub last_played_at: Option<i64>,
    pub tags: Vec<TagDto>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TagDto {
    pub id: i64,
    pub name: String,
    pub video_count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoQuery {
    /// 文件名或标签名模糊搜索
    #[serde(default)]
    pub keyword: String,
    /// 选中的标签 id
    #[serde(default)]
    pub tag_ids: Vec<i64>,
    /// true = AND（同时满足），false = OR（满足任一）
    #[serde(default)]
    pub tag_match_all: bool,
    /// all / positive / negative / zero / untagged
    #[serde(default = "default_status")]
    pub status: String,
    /// recommend / score / clicks / created / lastPlayed
    #[serde(default = "default_sort")]
    pub sort: String,
}

fn default_status() -> String {
    "all".to_string()
}

fn default_sort() -> String {
    "created".to_string()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub imported: usize,
    pub skipped_duplicate: usize,
    pub skipped_invalid: usize,
    pub errors: Vec<String>,
    /// 本次真正新增的记录 id，供前端投递抽帧任务
    pub imported_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayResult {
    pub click_count: i64,
    pub last_played_at: i64,
}
