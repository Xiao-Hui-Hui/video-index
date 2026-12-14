//! 推荐打分引擎（对应需求文档第 5 节）。
//!
//! RecommendScore(v) = SelfScore(v) + TagMatchScore(v)
//!   SelfScore(v)     = FeedbackPart(v) + ClickPart(v)
//!   TagMatchScore(v) = w_tag * Σ TagAffinity(t) / |T_v|^0.35
//!
//! 全部为纯函数，便于单元测试锁定算法行为。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// 公式权重，默认值取自需求文档建议值。可通过设置页覆盖。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Weights {
    /// 点击数权重（对数平滑）
    pub click: f64,
    /// 正反馈权重（对数平滑）
    pub pos: f64,
    /// 负反馈权重（线性）
    pub neg: f64,
    /// 标签匹配分总权重
    pub tag: f64,
    /// 标签数量归一化指数
    pub tag_norm_exp: f64,
    /// 标签贡献：正反馈基础值
    pub contrib_pos_base: f64,
    /// 标签贡献：正反馈对数系数
    pub contrib_pos_fb: f64,
    /// 标签贡献：点击对数系数
    pub contrib_pos_click: f64,
    /// 标签贡献：负反馈线性系数
    pub contrib_neg: f64,
    /// 标签贡献：零反馈时点击系数
    pub contrib_zero_click: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            click: 0.35,
            pos: 2.2,
            neg: 2.5,
            tag: 1.2,
            tag_norm_exp: 0.35,
            contrib_pos_base: 1.0,
            contrib_pos_fb: 0.6,
            contrib_pos_click: 0.15,
            contrib_neg: 1.2,
            contrib_zero_click: 0.05,
        }
    }
}

/// 参与推荐计算的视频特征（不含文件名等展示字段）。
#[derive(Debug, Clone)]
pub struct VideoFeature {
    pub id: i64,
    pub feedback_score: i64,
    pub click_count: i64,
    pub tag_ids: Vec<i64>,
}

/// 视频自身交互分：只依赖该视频的赞踩与点击数。
pub fn self_score(feedback_score: i64, click_count: i64, w: &Weights) -> f64 {
    feedback_part(feedback_score, w) + click_part(click_count, w)
}

/// 赞/踩贡献：非负用对数平滑，负数线性放大抑制。
pub fn feedback_part(feedback_score: i64, w: &Weights) -> f64 {
    if feedback_score >= 0 {
        w.pos * (1.0 + feedback_score as f64).ln()
    } else {
        w.neg * feedback_score as f64
    }
}

/// 点击数贡献：对数平滑的低权重弱正反馈。
pub fn click_part(click_count: i64, w: &Weights) -> f64 {
    w.click * (1.0 + click_count as f64).ln()
}

/// 单条视频对某个标签的偏好贡献。点踩视频产生负贡献，用于抑制相关标签。
pub fn tag_contrib(feedback_score: i64, click_count: i64, w: &Weights) -> f64 {
    if feedback_score > 0 {
        w.contrib_pos_base
            + w.contrib_pos_fb * (1.0 + feedback_score as f64).ln()
            + w.contrib_pos_click * (1.0 + click_count as f64).ln()
    } else if feedback_score < 0 {
        w.contrib_neg * feedback_score as f64
    } else {
        w.contrib_zero_click * (1.0 + click_count as f64).ln()
    }
}

/// 汇总全库视频对每个标签的偏好分。
pub fn tag_affinity(videos: &[VideoFeature], w: &Weights) -> HashMap<i64, f64> {
    let mut map: HashMap<i64, f64> = HashMap::new();
    for video in videos {
        let contrib = tag_contrib(video.feedback_score, video.click_count, w);
        for tag_id in &video.tag_ids {
            *map.entry(*tag_id).or_insert(0.0) += contrib;
        }
    }
    map
}

/// 候选视频的标签匹配分。无标签时为 0，按标签数量轻度归一化。
pub fn tag_match_score(tag_ids: &[i64], affinity: &HashMap<i64, f64>, w: &Weights) -> f64 {
    if tag_ids.is_empty() {
        return 0.0;
    }
    let sum: f64 = tag_ids
        .iter()
        .filter_map(|tag_id| affinity.get(tag_id).copied())
        .sum();
    let count = tag_ids.len() as f64;
    w.tag * sum / count.powf(w.tag_norm_exp)
}

pub fn recommend_score(video: &VideoFeature, affinity: &HashMap<i64, f64>, w: &Weights) -> f64 {
    self_score(video.feedback_score, video.click_count, w)
        + tag_match_score(&video.tag_ids, affinity, w)
}

/// 全库排序：返回 (video_id, 推荐分)，按分数降序，同分时 id 降序保证稳定。
pub fn rank(videos: &[VideoFeature], w: &Weights) -> Vec<(i64, f64)> {
    let affinity = tag_affinity(videos, w);
    let mut scored: Vec<(i64, f64)> = videos
        .iter()
        .map(|v| (v.id, recommend_score(v, &affinity, w)))
        .collect();
    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.0.cmp(&a.0))
    });
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn feature(id: i64, feedback: i64, clicks: i64, tags: &[i64]) -> VideoFeature {
        VideoFeature {
            id,
            feedback_score: feedback,
            click_count: clicks,
            tag_ids: tags.to_vec(),
        }
    }

    #[test]
    fn zero_interaction_has_zero_self_score() {
        let w = Weights::default();
        assert!(close(self_score(0, 0, &w), 0.0));
    }

    #[test]
    fn positive_feedback_uses_log_smoothing() {
        let w = Weights::default();
        assert!(close(self_score(3, 0, &w), 2.2 * 4f64.ln()));
    }

    #[test]
    fn negative_feedback_is_linear_and_punished_harder() {
        let w = Weights::default();
        assert!(close(self_score(-2, 0, &w), -5.0));
    }

    #[test]
    fn click_count_is_log_smoothed() {
        let w = Weights::default();
        assert!(close(self_score(0, 10, &w), 0.35 * 11f64.ln()));
    }

    #[test]
    fn video_without_tags_has_zero_tag_match() {
        let w = Weights::default();
        let affinity = tag_affinity(&[feature(1, 5, 5, &[10])], &w);
        assert!(close(tag_match_score(&[], &affinity, &w), 0.0));
    }

    #[test]
    fn upvoted_video_boosts_its_tags() {
        let w = Weights::default();
        assert!(close(tag_contrib(2, 0, &w), 1.0 + 0.6 * 3f64.ln()));
    }

    #[test]
    fn downvoted_video_suppresses_its_tags() {
        let w = Weights::default();
        assert!(close(tag_contrib(-1, 0, &w), -1.2));
    }

    #[test]
    fn zero_feedback_tag_contrib_only_counts_clicks() {
        let w = Weights::default();
        assert!(close(tag_contrib(0, 5, &w), 0.05 * 6f64.ln()));
    }

    #[test]
    fn tag_match_normalizes_by_tag_count() {
        let w = Weights::default();
        let mut affinity = HashMap::new();
        affinity.insert(1, 2.0);
        affinity.insert(2, 2.0);
        let single = tag_match_score(&[1], &affinity, &w);
        let double = tag_match_score(&[1, 2], &affinity, &w);
        assert!(close(single, 1.2 * 2.0));
        assert!(close(double, 1.2 * 4.0 / 2f64.powf(0.35)));
    }

    /// 业务规则：点踩视频会拉低同标签其他视频的推荐分。
    #[test]
    fn downvoted_video_drags_down_same_tag_neighbors() {
        let w = Weights::default();
        let with_negative = vec![
            feature(1, -5, 0, &[100]),
            feature(2, 0, 0, &[100]),
            feature(3, 0, 0, &[200]),
        ];
        let positive_only = vec![feature(2, 0, 0, &[100]), feature(3, 0, 0, &[200])];

        let ranked_neg = rank(&with_negative, &w);
        let ranked_pos = rank(&positive_only, &w);

        let score = |list: &[(i64, f64)], id: i64| list.iter().find(|(v, _)| *v == id).unwrap().1;
        // 视频 2 因同标签的点踩视频被拉低
        assert!(score(&ranked_neg, 2) < score(&ranked_pos, 2));
        // 无关标签的视频 3 不受影响
        assert!(close(score(&ranked_neg, 3), score(&ranked_pos, 3)));
    }

    #[test]
    fn ranking_is_descending_by_score() {
        let w = Weights::default();
        let videos = vec![
            feature(1, 0, 0, &[]),
            feature(2, 10, 0, &[]),
            feature(3, -3, 0, &[]),
        ];
        let ranked = rank(&videos, &w);
        assert_eq!(ranked[0].0, 2);
        assert_eq!(ranked[1].0, 1);
        assert_eq!(ranked[2].0, 3);
    }
}
