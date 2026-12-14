//! 用户设置持久化。配置文件放在 `data/settings.json`，随程序目录迁移。

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::paths;
use crate::recommend::Weights;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 是否启用后台抽帧与悬停预览
    pub preview_enabled: bool,
    /// 抽帧缓存上限（MB），超出后按最旧目录淘汰
    pub cache_limit_mb: u64,
    /// 推荐公式权重
    pub weights: Weights,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            preview_enabled: true,
            cache_limit_mb: 2048,
            weights: Weights::default(),
        }
    }
}

/// 解析设置文本。非法或缺失字段回退到默认值，保证旧配置文件可直接向上兼容。
pub fn from_json(text: &str) -> Settings {
    serde_json::from_str(text).unwrap_or_default()
}

pub fn to_json(settings: &Settings) -> String {
    serde_json::to_string_pretty(settings).unwrap_or_default()
}

pub fn load() -> Settings {
    std::fs::read_to_string(paths::settings_path())
        .map(|text| from_json(&text))
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    atomic_write(&paths::settings_path(), to_json(settings).as_bytes()).map_err(|e| e.to_string())
}

/// 原子写：先写同级 `.tmp` 再改名覆盖，避免断电/崩溃留下半份配置。
fn atomic_write(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = target.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_json_falls_back_to_defaults() {
        let settings = from_json("not json at all");
        assert!(settings.preview_enabled);
        assert_eq!(settings.cache_limit_mb, 2048);
    }

    /// 旧版配置缺少字段时必须补默认值，而不是整份失效。
    #[test]
    fn missing_fields_are_filled_with_defaults() {
        let settings = from_json(r#"{"previewEnabled": false}"#);
        assert!(!settings.preview_enabled);
        assert_eq!(settings.cache_limit_mb, 2048);
        assert!(settings.weights.pos > 0.0);
    }

    #[test]
    fn roundtrip_keeps_custom_weights() {
        let mut settings = Settings::default();
        settings.preview_enabled = false;
        settings.cache_limit_mb = 512;
        settings.weights.pos = 3.5;

        let restored = from_json(&to_json(&settings));

        assert!(!restored.preview_enabled);
        assert_eq!(restored.cache_limit_mb, 512);
        assert!((restored.weights.pos - 3.5).abs() < 1e-9);
        assert!((restored.weights.neg - settings.weights.neg).abs() < 1e-9);
    }
}
