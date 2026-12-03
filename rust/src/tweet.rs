//! 화면에 그리는 트윗. x.com 응답에서 쓰는 값만 골라 담는다 (parse.rs).
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Photo,
    Video,
    AnimatedGif,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Media {
    #[serde(rename = "type")]
    pub kind: MediaType,
    /// 사진 원본 또는 동영상 썸네일 (pbs.twimg.com)
    pub url: String,
    /// x.com 의 해당 미디어 페이지
    pub link: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Metrics {
    pub replies: i64,
    pub retweets: i64,
    pub quotes: i64,
    pub likes: i64,
    pub bookmarks: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub views: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub screen_name: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quoted {
    pub id: String,
    pub screen_name: String,
    pub name: String,
    pub text: String,
    pub media: Vec<Media>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tweet {
    pub id: String,
    pub author: Author,
    pub text: String,
    /// Unix 시각 (ms)
    pub created_at: i64,
    pub media_count: usize,
    pub media: Vec<Media>,
    pub metrics: Metrics,
    /// 내가 좋아요 했는지
    pub liked: bool,
    /// 리트윗이면 리트윗한 사람
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retweeted_by: Option<String>,
    /// 답글이면 답글 대상
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// 같은 대화(원글 + 답글들)는 같은 값. 상세 화면에서 관련 없는 트윗을 거르는 데 쓴다
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quoted: Option<Quoted>,
}

impl Tweet {
    pub fn url(&self) -> String {
        format!("https://x.com/{}/status/{}", self.author.screen_name, self.id)
    }
}
